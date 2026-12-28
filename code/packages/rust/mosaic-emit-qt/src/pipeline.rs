//! # Three-file pipeline entry point for the Qt/QML backend.
//!
//! This module is the Qt backend's consumer of the three-language pipeline
//! output produced by [`mosmodel-compiler`], [`moslayout-compiler`], and
//! [`mosstyle-compiler`]. The public entry point is [`from_pipeline`].
//!
//! ## QML in one paragraph (for readers new to Qt)
//!
//! QML is Qt's declarative UI language. A `.qml` file declares exactly one
//! top-level element; that element can host `property` declarations (the
//! analogue of React props or SwiftUI `@Binding`), `signal` declarations
//! (the analogue of React event callbacks), and child elements (the visible
//! tree). When the host application loads the QML file via
//! `QQmlApplicationEngine::load(...)`, the engine instantiates the tree,
//! exposes the properties for binding, and connects the signals to host
//! callbacks. The shape closely mirrors React: properties flow in, signals
//! flow out.
//!
//! ## Per-IR mapping
//!
//! | IR construct                  | QML construct                         |
//! |---|---|
//! | `MosmodelComponent.slots`     | `property <qmlType> name: <default>`  |
//! | `MosmodelComponent.emits`     | `signal name(<params>)`               |
//! | `LayoutNode { tag, … }`       | One QML element (see primitive table) |
//! | `LayoutPropValue::SlotRef(s)` | Bare identifier binding to property   |
//! | `StyleDef`                    | Not yet inlined (deferred — see lib)  |
//!
//! ## Primitive lowering table (first cut, UI28 §4.5 deferred work omitted)
//!
//! | moslayout tag | QML element                                                                  |
//! |---|---|
//! | `Box`         | `Item { ... }` — content-sized when it has children (see `content_sizing_lines`) |
//! | `Row`         | `RowLayout { ... }`                                                         |
//! | `Column`      | `ColumnLayout { ... }` — UI28 §2.2 introduces a *data* `Column`; this is the **layout** Column. Tracked. |
//! | `Text`        | `Text { text: "..." }` or `Text { text: slotName }` for slot-ref content    |
//! | `Spacer`      | `Item { Layout.fillWidth: true; Layout.fillHeight: true }`                  |
//! | `Image`       | `Image { source: "..." }`                                                   |
//! | `Icon`        | `BusyIndicator` for `spinner`; accessible semantic `Label` otherwise         |
//! | `Divider`     | `Rectangle { height: 1; color: "#888"; Layout.fillWidth: true }`            |
//! | `Stack`       | `Item { ... }` with `anchors.fill: parent` on each child — Z-axis overlay; NOT content-sized (would be a binding loop) |
//! | `HostInput`   | `TextInput { ... }` or `TextField { ...; placeholderText: ... }`            |
//! | `HostButton`  | `Button { text: ...; enabled: ...; onClicked: ... }` (Controls 2.15)        |
//! | `HostScroll`  | `ScrollView { ... children ... }`                                           |
//! | `HostDialog`  | `Popup { modal: ...; visible: ...; closePolicy: ...; contentItem: ColumnLayout { ... } }` (Controls 2.15) |
//! | `HostNavigationSplit` | `SplitView { Item { Accessible.role: Accessible.Pane; ... } Item { SplitView.fillWidth: true; ... } }` |
//! | `HostTable`   | Canonical dynamic Grid shapes use `TableView` + `HorizontalHeaderView`; other shapes retain the structural layout fallback |
//! | `For`         | `Repeater { model: <coll>; delegate: Item { property var <as>: modelData; <children> } }` — see `emit_for_qml` |
//! | `If`/`Else`   | `Loader { active: <cond>; sourceComponent: Component { ... } }` pairs — see `emit_if_qml` |
//!
//! ## What this emitter does NOT yet do
//!
//! See the module-level doc on the crate root (`src/lib.rs`). The short list:
//! Cell/data-Column/Grid v3 primitives (UI28 §2) outside the canonical Grid
//! package shape, and general `connects` wiring from `EmitRef` props to signal
//! emissions on arbitrary non-host nodes. Canonical dynamic HostTable layouts
//! use a generated `QAbstractTableModel` shell and native QML `TableView`.
//!
//! ## Why the root is always `Item`
//!
//! QML requires exactly one top-level element per file. We always wrap the
//! component in an `Item` even if the moslayout tree is itself a single
//! container. Reasons:
//!
//! 1. **Slots / signals belong on the component wrapper**, not on the inner
//!    layout. If we lifted them onto, say, a top-level `RowLayout` instead,
//!    the host would be binding to a *layout primitive*'s namespace — fragile
//!    and confusing. The wrapper `Item` cleanly carries the component's
//!    public interface; the inner element is purely structural.
//! 2. **`Item` is the lightest QML element**: zero painting, no layout
//!    behaviour. It costs nothing at runtime and disappears visually.
//!
//! ### …but a bare `Item` must be told its size
//!
//! "No layout behaviour" cuts both ways, and this was a real bug. `Item`
//! is the one QtQuick container with **no intrinsic size**: it publishes
//! `implicitWidth`/`implicitHeight` of `0` and does *not* grow to fit its
//! children — they are simply allowed to paint outside it. Every other
//! lowering in the table above (`Rectangle`, `Text`, `Image`, the
//! `Controls` widgets, `RowLayout`/`ColumnLayout`) computes an implicit
//! size from its content.
//!
//! That matters because `implicitWidth`/`implicitHeight` is precisely the
//! channel a QML layout reads to decide how much room to give a child. A
//! sizeless root therefore collapses inside any `RowLayout` /
//! `ColumnLayout` / `GridLayout`: every sibling is handed zero width, so
//! they all land at the same coordinate and paint on top of each other.
//! The root — and every other `Item` this emitter produces that is meant
//! to be transparent to layout — must publish a content-derived implicit
//! size. See [`content_sizing_lines`] for the mechanism, the choice of
//! `childrenRect`, and the binding-loop pitfall that rules `Stack` out.
//!
//! Note that a component anchored by its consumer
//! (`Mosaic.Foo { anchors.fill: parent }`) sizes from the anchor and
//! never consults `implicitWidth` — which is why this went unnoticed for
//! so long: the in-tree Qt host does exactly that.
//!
//! ### …and the size it is told must reach the layout root
//!
//! The other direction matters too. When the window (or a consumer's
//! anchor) sizes the root `Item`, nothing below it follows unless it is
//! bound. A `Row` / `Column` layout root is therefore anchored to the root
//! `Item` (UI21 §2.2), and the root then reads that layout's *implicit*
//! size instead of `childrenRect`, which would loop through the anchors.
//! Without it a `HostScroll` in a `Column` shell was as tall as its content
//! and never scrolled (EN-6, #18477). See [`component_root_binding_lines`].

use std::cell::{Cell, RefCell};
use std::fmt::Write as _;
use std::rc::Rc;

use std::collections::{HashMap, HashSet};

use moslayout_compiler::{LayoutDef, LayoutNode, LayoutPropValue, ScrollAxis};
use mosmodel_compiler::{
    EmitDecl, EmitPayloadType, ListInnerType, MosmodelComponent, SlotDecl, SlotType,
};
use mosstyle_compiler::{StyleDef, StyleProp};

// =====================================================================
// Public API
// =====================================================================

/// The result of compiling a three-file pipeline triple to QML source.
///
/// Field names mirror the React backend's `PipelineEmitResult` so callers
/// (such as the `mosaic-compile` CLI) can treat all pipeline backends
/// uniformly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineEmitResult {
    /// The complete QML source.
    pub output: String,
    /// The component's PascalCase name (matches the source `.mil` / `.mll` files).
    pub component_name: String,
}

#[cfg(test)]
mod letter_spacing_tests {
    use super::*;

    #[test]
    fn css_em_tracking_lowers_to_qt_pixels() {
        let props = vec![
            StyleProp {
                name: "font-size".into(),
                value: "10.5px".into(),
            },
            StyleProp {
                name: "letter-spacing".into(),
                value: "0.06em".into(),
            },
        ];

        assert!(
            qml_text_part_style_lines(&props)
                .iter()
                .any(|line| line == "font.letterSpacing: 0.66")
        );
    }

    #[test]
    fn uppercase_text_transform_lowers_to_qt_capitalization() {
        let props = vec![StyleProp {
            name: "text-transform".into(),
            value: "uppercase".into(),
        }];

        assert!(
            qml_text_part_style_lines(&props)
                .iter()
                .any(|line| line == "font.capitalization: Font.AllUppercase")
        );
    }
}

/// Errors the Qt pipeline emitter can return.
///
/// Variants are intentionally string-bearing rather than rich values: the
/// downstream consumer (CLI) is expected to print the `Display` form
/// verbatim, so embedding the offending name in the message keeps the
/// error message self-explanatory without additional plumbing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipelineEmitError {
    /// The mosmodel component name and the moslayout component name disagree.
    /// Authoring error — almost always a manifest typo.
    ComponentNameMismatch { mosmodel: String, moslayout: String },
    /// A slot name fails the safe-identifier check after camelCase conversion.
    /// The mosmodel grammar already enforces a safe shape; this is a defense-
    /// in-depth check at lowering time.
    UnsafeSlotName(String),
    /// An emit name fails the same safe-identifier check.
    UnsafeEmitName(String),
    /// A moslayout primitive tag is not recognised by the Qt backend.
    /// See the primitive table at the top of this module for the supported
    /// set.
    UnknownPrimitive(String),
    /// #13052: a `HostLink.href` literal uses a URI scheme outside the
    /// `http`/`https`/`mailto` allowlist. `Qt.openUrlExternally` hands the
    /// clicked link straight to the OS shell, so an unvalidated scheme
    /// (`file:`, a custom protocol handler, ...) would launch arbitrary
    /// local content rather than open as a web link. Rejected rather than
    /// escaped -- no escaping makes an unsafe scheme safe.
    UnsafeUriScheme(String),
    InvalidTypography(String),
    /// A layout variant (UI48 §7.10) that cannot be written into the Qt
    /// project: a name that cannot become a QML type, a type name the
    /// default layout or the shell already owns, one chosen twice, or a rule
    /// condition that is not a wire-name key and a lowercase value.
    InvalidLayoutVariant(String),
}

impl std::fmt::Display for PipelineEmitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidTypography(reason) => write!(f, "invalid Qt typography: {reason}"),
            Self::InvalidLayoutVariant(detail) => write!(f, "invalid layout variant: {detail}"),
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
                "moslayout primitive '{t}' is not yet supported by the Qt/QML emitter"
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
// UI32-K-qt — `--emit-project` Qt6 + CMake app shell
//
// Mirrors L2 (React #4297), L3 (HTML #4309), L4 (WebComponent #4315),
// L5 (Flutter #4319): EmitOptions / ProjectFiles /
// from_pipeline_with_options.
//
// When `--emit-project` is on, emits a complete CMake-driven Qt6
// project alongside the component .qml. Author runs `cmake -B build
// && cmake --build build && ./build/<Component>` to see the
// component on a desktop window.
// =====================================================================

/// Options controlling the Qt/QML emitter's behaviour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmitOptions {
    /// Also emit `CMakeLists.txt`, `main.cpp`, `qmldir`, `README.md`
    /// alongside the component `.qml`. Default `false`.
    pub emit_project: bool,

    /// Require the standard Rust application runtime and emit no sample or
    /// nullable-host fallback. Used by the `native-complete` package profile.
    pub require_runtime: bool,

    /// Pinned Qt6 version constraint to write into `CMakeLists.txt`'s
    /// `find_package(Qt6 REQUIRED ...)`. UI32 spec §3.6.3 requires
    /// exact pinning. Default `"6.8"`, the first Qt release with native
    /// assistive-technology announcements used by UI35 drag/drop.
    pub pinned_qt_version: String,

    /// Pinned CMake minimum-required version. Default `"3.21"` — the
    /// floor Qt6 + AUTOUIC support requires.
    pub pinned_cmake_min: String,

    /// CMake C++ standard. Default `"17"` — Qt6's documented minimum.
    pub pinned_cxx_standard: String,

    /// Story fixture values keyed by slot name. The generated `main.cpp`
    /// passes these to `QQuickView::setInitialProperties`, so a demo app or a
    /// component page shows the story's own values instead of the component's
    /// declared property defaults.
    ///
    /// They are set from the *shell*, never written into the component `.qml`:
    /// the component artifact is reusable and must stay identical whichever
    /// story is being previewed.
    ///
    /// `require_runtime` ignores this. That shell builds its initial
    /// properties from `mosaicHost.propsRequired()` and is defined to take
    /// every value from the runtime.
    pub slot_values: HashMap<String, String>,

    /// The root component's layout variants the window switches between at
    /// run time, in rule order (UI48 §7.10, ENV3). Empty -- the default --
    /// mounts the default layout only and leaves every project file byte for
    /// byte as before. Each variant's root must be in the project as
    /// `<Component>.<variant>.qml` (see [`from_pipeline_variant`]); the
    /// generated `CMakeLists.txt` compiles it as the QML type
    /// `<Component><Variant>`.
    pub layout_variants: Vec<LayoutChoice>,
}

/// One run-time layout choice (UI48 §7.10): mount `variant`'s root when every
/// condition holds.
///
/// Conditions are keyed by `mosaic-app-runtime`'s **wire names** -- the keys
/// of the map `MosaicHost::environmentReport` answers (`sizeClass`,
/// `pointer`, ...) -- not the manifest's kebab-case axis keys, because the
/// generated selector tests them against that map. The package builder
/// translates them (`EnvironmentAxis::wire_name`); both halves are checked
/// again here before they are written into C++.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutChoice {
    pub variant: String,
    pub conditions: Vec<(String, String)>,
    /// How many native table models the variant's root takes
    /// ([`native_table_model_count`] of its layout). A QML root refuses an
    /// initial property it does not declare -- `setInitialProperties` with an
    /// unknown name leaves the view in `Error` (checked on Qt 6.4) -- so the
    /// shell must know, per root, whether to hand it the models, and must
    /// allocate enough for whichever root is showing.
    pub native_table_models: usize,
}

impl Default for EmitOptions {
    fn default() -> Self {
        Self {
            emit_project: false,
            require_runtime: false,
            pinned_qt_version: "6.8".to_string(),
            pinned_cmake_min: "3.21".to_string(),
            pinned_cxx_standard: "17".to_string(),
            slot_values: HashMap::new(),
            layout_variants: Vec::new(),
        }
    }
}

/// Project-shaped artifacts emitted when `EmitOptions::emit_project`
/// is on. Four files — enough for `cmake -B build && cmake --build
/// build && ./build/<Component>` to launch a Qt6 desktop window
/// hosting the component.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectFiles {
    /// `CMakeLists.txt` — pinned Qt6 + CMake versions, `find_package(Qt6
    /// REQUIRED COMPONENTS Quick QuickControls2 QmlImportScanner)`, executable
    /// target that links Qt6::Quick, Qt6::QuickControls2, and embeds the QML via
    /// `qt_add_qml_module`. The component `.qml` lands inside the
    /// QML module.
    pub cmake_lists: String,
    /// `main.cpp` — `QGuiApplication` + `QQuickView`
    /// loading the component QML from the embedded QML module. Falls
    /// through gracefully if the view fails to instantiate it
    /// (returns -1).
    pub main_cpp: String,
    /// `qmldir` — Qt's QML module descriptor. Lists the component
    /// as the module's export. The module name is `Mosaic.<Component>`
    /// (derived inline; the single-component CLI path doesn't have
    /// a mosaic-package.toml so we can't use the artifact-builder's
    /// `qmldir_module_name` helper directly).
    pub qmldir: String,
    /// `README.md` — prereqs (Qt6 6.8+, CMake 3.21+, a C++17
    /// compiler), build + run commands, file map.
    pub readme: String,
}

/// Extended pipeline result — carries the optional `ProjectFiles`
/// when `emit_project` is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineEmitResultWithProject {
    pub output: String,
    pub component_name: String,
    pub project: Option<ProjectFiles>,
}

/// Compile a three-file Mosaic pipeline triple to QML with explicit
/// emit options.
pub fn from_pipeline_with_options(
    interface: &MosmodelComponent,
    layout: &LayoutDef,
    style: &StyleDef,
    options: &EmitOptions,
) -> Result<PipelineEmitResultWithProject, PipelineEmitError> {
    let component =
        from_pipeline_with_runtime_policy(interface, layout, style, options.require_runtime)?;

    let project = if options.emit_project {
        // Every layout choice is spliced into C++ and CMake, so it is checked
        // before any project file is written (UI48 §7.10).
        validate_layout_choices(&component.component_name, &options.layout_variants)?;
        Some(build_qt_project_files(
            &component.component_name,
            &interface.slots,
            count_native_table_models(&layout.root),
            options,
        ))
    } else {
        None
    };

    Ok(PipelineEmitResultWithProject {
        output: component.output,
        component_name: component.component_name,
        project,
    })
}

/// Build the four Qt-shell side files for a single component.
///
/// UI32 spec §3.6.2 Qt row: no per-PR identifier shape constraint
/// beyond upstream — CMake target names exclude `-` (validated by
/// `validate_component_name` upstream as ASCII identifier shape).
/// The qmldir module name follows the QML PascalCase convention,
/// which the upstream-validated component name already satisfies.
fn build_qt_project_files(
    name: &str,
    slots: &[SlotDecl],
    native_table_count: usize,
    options: &EmitOptions,
) -> ProjectFiles {
    // Single-component QML module name: `Mosaic.<Component>`.
    // (The artifact-builder's `qmldir_module_name` derives from
    // package name; the single-component CLI path has no package
    // context, so we inline the convention here.)
    let module_name = format!("Mosaic.{name}");
    ProjectFiles {
        cmake_lists: build_cmake_lists(name, &module_name, options),
        main_cpp: build_main_cpp(
            name,
            &module_name,
            slots,
            native_table_count,
            options.require_runtime,
            &options.slot_values,
            &options.layout_variants,
        ),
        qmldir: build_qmldir(name, &module_name, &options.layout_variants),
        readme: build_qt_readme(name, &module_name, options.require_runtime),
    }
}

const BANNER_CMAKE: &str = "# AUTO-GENERATED by mosaic-compile --emit-project. Edits will be overwritten on next emit.\n# Fork the file (remove this banner) to customise.\n";
const BANNER_CPP: &str = "// AUTO-GENERATED by mosaic-compile --emit-project. Edits will be overwritten on next emit.\n// Fork the file (remove this banner) to customise.\n";
const BANNER_QMLDIR: &str = "# AUTO-GENERATED by mosaic-compile --emit-project. Edits will be overwritten on next emit.\n# Fork the file (remove this banner) to customise.\n";
const BANNER_MD: &str = "<!-- AUTO-GENERATED by mosaic-compile in emit-project mode. Edits will be overwritten on next emit. -->\n<!-- Fork the file (remove this banner) to customise. -->\n";

fn build_cmake_lists(name: &str, module_name: &str, options: &EmitOptions) -> String {
    let runtime_sources = if options.require_runtime {
        format!("target_sources({name} PRIVATE MosaicHost.cpp MosaicHost.h)\n")
    } else {
        format!(
            "if(EXISTS \"${{CMAKE_CURRENT_SOURCE_DIR}}/MosaicHost.cpp\")\n  target_sources({name} PRIVATE MosaicHost.cpp MosaicHost.h)\nendif()\n"
        )
    };
    format!(
        "{BANNER_CMAKE}cmake_minimum_required(VERSION {})\nproject({} VERSION 0.1.0 LANGUAGES CXX)\n\nset(CMAKE_CXX_STANDARD {})\nset(CMAKE_CXX_STANDARD_REQUIRED ON)\nset(CMAKE_AUTOMOC ON)\n\nfind_package(Qt6 {} REQUIRED COMPONENTS Quick QuickControls2 QmlImportScanner Widgets)\nqt_standard_project_setup(REQUIRES {})\n\nqt_add_executable({} main.cpp)\n\n{}\nqt_add_qml_module({}\n  URI {}\n  VERSION 1.0\n  QML_FILES {}.qml\n)\n\ntarget_link_libraries({} PRIVATE Qt6::Quick Qt6::QuickControls2 Qt6::Widgets)\n\nforeach(_mosaic_native_library IN ITEMS engram_capi.dll libengram_capi.dylib libengram_capi.so venture_browser_qt.dll libventure_browser_qt.dylib libventure_browser_qt.so)\n  if(EXISTS \"${{CMAKE_CURRENT_SOURCE_DIR}}/${{_mosaic_native_library}}\")\n    add_custom_command(TARGET {} POST_BUILD\n      COMMAND ${{CMAKE_COMMAND}} -E copy_if_different\n        \"${{CMAKE_CURRENT_SOURCE_DIR}}/${{_mosaic_native_library}}\"\n        \"$<TARGET_FILE_DIR:{}>/${{_mosaic_native_library}}\"\n    )\n  endif()\nendforeach()\n",
        options.pinned_cmake_min,
        name,
        options.pinned_cxx_standard,
        options.pinned_qt_version,
        options.pinned_qt_version,
        name,
        runtime_sources,
        name,
        module_name,
        name,
        name,
        name,
        name,
    ) + &layout_variants_cmake(name, &options.layout_variants)
}

/// The CMake that puts the root's selectable layout variants into the QML
/// module (UI48 §7.10, ENV2) -- empty without variants, so a package with one
/// layout gets exactly the `CMakeLists.txt` it always had.
fn layout_variants_cmake(name: &str, layout_variants: &[LayoutChoice]) -> String {
    if layout_variants.is_empty() {
        return String::new();
    }
    let mut out = String::from(concat!(
        "\n# UI48 ENV2 (§7.10): every layout the window can switch to is in the QML\n",
        "# module, each a QML type of its own, so main.cpp can mount whichever the\n",
        "# window's environment selects.\n",
    ));
    for choice in layout_variants {
        out.push_str(
            &layout_variant_cmake(name, name, &choice.variant)
                .expect("layout choices are validated before the project is built"),
        );
    }
    out
}

/// Two CMake lines that compile `<component>.<variant>.qml` into `target`'s
/// QML module as the type `<Component><Variant>` (UI48 §7.10).
///
/// The file keeps Mosaic's artifact name -- the one every backend writes a
/// variant under (`EngramApp.touch.qml`) -- and the type name is declared
/// beside it. Without `QT_QML_SOURCE_TYPENAME`, `qt_add_qml_module` names a
/// file's type after the text before its FIRST dot, which would register
/// the variant as a second `EngramApp`:
///
/// ```text
/// set_source_files_properties(EngramApp.touch.qml PROPERTIES QT_QML_SOURCE_TYPENAME EngramAppTouch)
/// qt_target_qml_sources(EngramApp QML_FILES EngramApp.touch.qml)
/// ```
///
/// (Checked on Qt 6.4: the module's `qmldir` then reads
/// `EngramAppTouch 1.0 EngramApp.touch.qml`.) `None` for a variant that
/// cannot name a QML type.
pub fn layout_variant_cmake(target: &str, component: &str, variant: &str) -> Option<String> {
    let type_name = variant_type_name(component, variant)?;
    Some(format!(
        "set_source_files_properties({component}.{variant}.qml PROPERTIES QT_QML_SOURCE_TYPENAME {type_name})\nqt_target_qml_sources({target} QML_FILES {component}.{variant}.qml)\n"
    ))
}

fn push_native_table_model_includes(out: &mut String, native_table_count: usize) {
    if native_table_count == 0 {
        return;
    }
    out.push_str("#include <QAbstractTableModel>\n");
    out.push_str("#include <QByteArray>\n");
    out.push_str("#include <QHash>\n");
    out.push_str("#include <QModelIndex>\n");
    out.push_str("#include <QVariantList>\n");
    out.push_str("#include <QVariantMap>\n");
}

fn push_native_table_model_class(out: &mut String, native_table_count: usize) {
    if native_table_count == 0 {
        return;
    }
    out.push_str(
        r#"
class MosaicTableModel final : public QAbstractTableModel
{
  Q_OBJECT
  Q_PROPERTY(QVariantList headers READ headers WRITE setHeaders NOTIFY headersChanged)
  Q_PROPERTY(QVariantList rows READ rows WRITE setRows NOTIFY rowsChanged)

public:
  explicit MosaicTableModel(QObject *parent = nullptr) : QAbstractTableModel(parent) {}

  QVariantList headers() const { return headers_; }
  QVariantList rows() const { return rows_; }

  void setHeaders(const QVariantList &headers)
  {
    if (headers_ == headers) return;
    beginResetModel();
    headers_ = headers;
    endResetModel();
    emit headersChanged();
  }

  void setRows(const QVariantList &rows)
  {
    if (rows_ == rows) return;
    beginResetModel();
    rows_ = rows;
    endResetModel();
    emit rowsChanged();
  }

  int rowCount(const QModelIndex &parent = QModelIndex()) const override
  {
    return parent.isValid() ? 0 : rows_.size();
  }

  int columnCount(const QModelIndex &parent = QModelIndex()) const override
  {
    return parent.isValid() ? 0 : headers_.size();
  }

  QVariant data(const QModelIndex &index, int role = Qt::DisplayRole) const override
  {
    if (!index.isValid() || role != Qt::DisplayRole || index.row() >= rows_.size()) return {};
    const QVariantList row = rows_.at(index.row()).toList();
    return index.column() < row.size() ? row.at(index.column()) : QVariant{};
  }

  QVariant headerData(int section, Qt::Orientation orientation,
                      int role = Qt::DisplayRole) const override
  {
    if (orientation == Qt::Horizontal && role == Qt::DisplayRole && section < headers_.size()) {
      return headers_.at(section);
    }
    return QAbstractTableModel::headerData(section, orientation, role);
  }

  QHash<int, QByteArray> roleNames() const override
  {
    return {{Qt::DisplayRole, QByteArrayLiteral("display")}};
  }

signals:
  void headersChanged();
  void rowsChanged();

private:
  QVariantList headers_;
  QVariantList rows_;
};

"#,
    );
}

fn push_native_table_model_setup(out: &mut String, indent: &str, native_table_count: usize) {
    if native_table_count == 0 {
        return;
    }
    writeln!(out, "{indent}QVariantList mosaicNativeTableModels;").unwrap();
    writeln!(
        out,
        "{indent}mosaicNativeTableModels.reserve({native_table_count});"
    )
    .unwrap();
    writeln!(
        out,
        "{indent}for (int index = 0; index < {native_table_count}; ++index) {{"
    )
    .unwrap();
    writeln!(
        out,
        "{indent}  mosaicNativeTableModels.append(QVariant::fromValue(static_cast<QObject *>(new MosaicTableModel(&view))));"
    )
    .unwrap();
    writeln!(out, "{indent}}}").unwrap();
}

fn push_main_moc(out: &mut String, native_table_count: usize) {
    if native_table_count > 0 {
        out.push_str("\n#include \"main.moc\"\n");
    }
}

/// UI48 ENV4 (§7.6): the window tells the runtime its environment. Emitted
/// into every `main.cpp` that has a host, as free functions before `main`.
///
/// - The report is the six UI48 §4 values, from `MosaicHost::environmentReport`
///   (the thresholds live in the host, beside the wire names).
/// - Width and height changes and a colour scheme change (Qt 6.5+; earlier
///   Qts read the palette once) send it; the host drops a report equal to the
///   last one taken, so dragging a window's edge sends nothing until a size
///   class or orientation flips.
/// - An answer with props is applied as the QML applies any response; a
///   refusal is logged, and never applied -- its empty props would blank the
///   screen.
/// - A report that arrives while effects settle (a modal file dialog runs a
///   nested event loop inside the settle) waits for one restartable timer
///   instead of dispatching in the middle.
const ENVIRONMENT_OBSERVER_CPP: &str = r#"#include <QDebug>
#include <QMetaObject>
#include <QPalette>
#include <QStyleHints>
#include <QTimer>
#include <QWindow>

// UI48 ENV4 (§7.6): the colour scheme the window is drawn in.
static bool mosaicPrefersDark()
{
#if QT_VERSION >= QT_VERSION_CHECK(6, 5, 0)
  const auto scheme = QGuiApplication::styleHints()->colorScheme();
  if (scheme != Qt::ColorScheme::Unknown) return scheme == Qt::ColorScheme::Dark;
#endif
  const auto palette = QGuiApplication::palette();
  return palette.color(QPalette::Window).lightness()
      < palette.color(QPalette::WindowText).lightness();
}

// UI48 ENV4 (§7.6): report the window's environment now, and again whenever a
// bucket may have flipped.
static void mosaicObserveEnvironment(QQuickView &view, MosaicHost &host)
{
  auto *retry = new QTimer(&host);
  retry->setSingleShot(true);
  retry->setInterval(100);
  const auto report = [&view, &host, retry]() {
    if (host.isSettling()) {
      retry->start();
      return;
    }
    const auto response = host.reportEnvironment(
        MosaicHost::environmentReport(view.width(), view.height(), mosaicPrefersDark()));
    if (response.contains(QStringLiteral("error"))) {
      qWarning().noquote() << "host error:" << response.value(QStringLiteral("error")).toString();
      return;
    }
    const auto props = response.value(QStringLiteral("props"));
    if (props.isValid() && !props.isNull() && view.rootObject() != nullptr) {
      QMetaObject::invokeMethod(view.rootObject(), "applyMosaicResponse",
                                Q_ARG(QVariant, QVariant::fromValue(response)));
    }
  };
  QObject::connect(retry, &QTimer::timeout, &host, report);
  QObject::connect(&view, &QWindow::widthChanged, &host, report);
  QObject::connect(&view, &QWindow::heightChanged, &host, report);
#if QT_VERSION >= QT_VERSION_CHECK(6, 5, 0)
  QObject::connect(QGuiApplication::styleHints(), &QStyleHints::colorSchemeChanged, &host, report);
#endif
  report();
}

"#;

// =====================================================================
// UI48 ENV2/ENV3 (§7.10) — the layout a window with variants shows
//
// Without layout variants every function below contributes nothing, and
// `main.cpp` is byte for byte what it was before. With them, `main.cpp`
// gains, between `mosaicPrefersDark` and the observer:
//
//   struct MosaicLayoutRule { variant, source, conditions };
//   mosaicLayoutRules()          the rules as data, in rule order
//   mosaicLayoutVariant(env)     select_variant: first match, else ""
//   mosaicLayoutUrl(env)         the root that variant mounts
//   mosaicLayoutProps(view, h)   what a newly mounted root starts with
//   mosaicMountLayout(...)       create a root (setInitialProperties + setSource)
//   mosaicSwitchLayout(...)      mount another root when the selection changes
//
// and each report the observer builds also starts a zero-interval timer
// that calls `mosaicSwitchLayout` once the event loop is back -- deferred,
// because swapping the view's source deletes the old root, and coalesced, so
// a burst of resize ticks switches once (see `environment_observer_cpp`).
//
// Why the C++ shell, not QML: a `QQuickView`'s root IS the component (the
// host sets its properties and calls its `applyMosaicResponse`), so a QML
// wrapper choosing between roots would have to redeclare and forward every
// slot. Swapping the view's source keeps each root exactly what it is when
// it is the only one. The app's state lives in the runtime; a new root is
// created with the props the old one showed and loses nothing but its own
// QML state (a text field's cursor, say).
// =====================================================================

/// The highest native-table-model count any root of the shell takes: the
/// models are allocated once, for whichever root is showing.
fn shell_native_table_count(native_table_count: usize, layout_variants: &[LayoutChoice]) -> usize {
    layout_variants
        .iter()
        .map(|choice| choice.native_table_models)
        .fold(native_table_count, usize::max)
}

/// The rules as C++ data and the pure functions that apply them. Nothing in
/// here touches the host, so the sample shell can emit it outside its
/// `#if MOSAIC_HAS_HOST` (`[[maybe_unused]]` keeps a host-less build quiet).
fn layout_selector_cpp(
    name: &str,
    module_name_slash: &str,
    native_table_count: usize,
    layout_variants: &[LayoutChoice],
) -> String {
    let default_source = format!("qrc:/qt/qml/{module_name_slash}/{name}.qml");
    let source_of =
        |variant: &str| format!("qrc:/qt/qml/{module_name_slash}/{name}.{variant}.qml");
    let mut rules = String::new();
    for choice in layout_variants {
        let conditions = choice
            .conditions
            .iter()
            .map(|(axis, value)| format!("{{\"{axis}\", \"{value}\"}}"))
            .collect::<Vec<_>>()
            .join(", ");
        writeln!(
            rules,
            "      {{\"{}\", \"{}\", {{{conditions}}}}},",
            choice.variant,
            source_of(&choice.variant)
        )
        .unwrap();
    }
    let mut out = format!(
        concat!(
            "#include <QStringList>\n",
            "#include <QVariantMap>\n",
            "#include <exception>\n",
            "#include <utility>\n",
            "#include <vector>\n\n",
            "// UI48 ENV3 (§7.10): which layout the window shows.\n",
            "//\n",
            "// Each layout's root is its own QML type in this module: the default\n",
            "// {name}.qml is {name}, and a variant's {name}.<variant>.qml is\n",
            "// {name}<Variant> (CMakeLists.txt names it). The rules are the package's\n",
            "// `[[app.layouts]]` (or the conventional ones), in rule order, keyed by\n",
            "// mosaic-app-runtime's wire names -- the keys MosaicHost::environmentReport\n",
            "// answers.\n",
            "struct MosaicLayoutRule\n",
            "{{\n",
            "  const char *variant;\n",
            "  const char *source;\n",
            "  std::vector<std::pair<const char *, const char *>> conditions;\n",
            "}};\n\n",
            "[[maybe_unused]] static const std::vector<MosaicLayoutRule> &mosaicLayoutRules()\n",
            "{{\n",
            "  static const std::vector<MosaicLayoutRule> rules{{\n",
            "{rules}",
            "  }};\n",
            "  return rules;\n",
            "}}\n\n",
            "// The first variant whose conditions all hold, or an empty string for the\n",
            "// default layout -- select_variant's semantics (mosaic-package-manifest).\n",
            "// A rule with no conditions always holds; an environment without a rule's\n",
            "// axis never matches it.\n",
            "[[maybe_unused]] static QString mosaicLayoutVariant(const QVariantMap &environment)\n",
            "{{\n",
            "  for (const auto &rule : mosaicLayoutRules()) {{\n",
            "    bool holds = true;\n",
            "    for (const auto &[axis, value] : rule.conditions) {{\n",
            "      if (environment.value(QString::fromLatin1(axis)).toString() != QLatin1String(value)) {{\n",
            "        holds = false;\n",
            "        break;\n",
            "      }}\n",
            "    }}\n",
            "    if (holds) return QString::fromLatin1(rule.variant);\n",
            "  }}\n",
            "  return QString();\n",
            "}}\n\n",
            "// The root a window with this environment shows.\n",
            "[[maybe_unused]] static QUrl mosaicLayoutUrl(const QVariantMap &environment)\n",
            "{{\n",
            "  const auto variant = mosaicLayoutVariant(environment);\n",
            "  for (const auto &rule : mosaicLayoutRules()) {{\n",
            "    if (variant == QLatin1String(rule.variant)) return QUrl(QString::fromLatin1(rule.source));\n",
            "  }}\n",
            "  return QUrl(QStringLiteral(\"{default_source}\"));\n",
            "}}\n\n",
            "// Whether `source` is one of this shell's layout roots (and not, say, a\n",
            "// startup surface), so only a layout is ever swapped for another.\n",
            "[[maybe_unused]] static bool mosaicIsLayoutRoot(const QUrl &source)\n",
            "{{\n",
            "  if (source == QUrl(QStringLiteral(\"{default_source}\"))) return true;\n",
            "  for (const auto &rule : mosaicLayoutRules()) {{\n",
            "    if (source == QUrl(QString::fromLatin1(rule.source))) return true;\n",
            "  }}\n",
            "  return false;\n",
            "}}\n\n",
        ),
        name = name,
        rules = rules,
        default_source = default_source,
    );
    if shell_native_table_count(native_table_count, layout_variants) > 0 {
        // Only the roots whose layouts hold a native table declare
        // `mosaicNativeTableModels`, and a QML root refuses an initial
        // property it does not declare.
        let mut takers = Vec::new();
        if native_table_count > 0 {
            takers.push(default_source.clone());
        }
        for choice in layout_variants.iter().filter(|c| c.native_table_models > 0) {
            takers.push(source_of(&choice.variant));
        }
        let test = takers
            .iter()
            .map(|source| format!("source == QUrl(QStringLiteral(\"{source}\"))"))
            .collect::<Vec<_>>()
            .join("\n      || ");
        write!(
            out,
            concat!(
                "// Whether `source`'s root declares `mosaicNativeTableModels`. A QML root\n",
                "// refuses an initial property it does not declare, so the models go only\n",
                "// to the roots whose layouts hold a native table.\n",
                "[[maybe_unused]] static bool mosaicLayoutTakesTableModels(const QUrl &source)\n",
                "{{\n",
                "  return {test};\n",
                "}}\n\n",
            ),
            test = test
        )
        .unwrap();
    }
    out
}

/// What a newly mounted root starts with, and the mount itself (UI48 §7.10).
/// Needs the host, so the sample shell emits it inside `#if MOSAIC_HAS_HOST`.
///
/// The strict shell gives a root the runtime's props, checked and mapped to
/// QML names exactly as at startup (`propsRequired`). The sample shell
/// carries each slot's value from the old root: every layout of a component
/// has the same slots (UI30 puts a variant on the layout, never the
/// interface), so whatever it showed -- a runtime's props, or its own sample
/// values -- reaches the other layout unchanged.
fn layout_mount_cpp(slots: &[SlotDecl], require_runtime: bool, shell_tables: usize) -> String {
    let mut out = String::new();
    if require_runtime {
        out.push_str(concat!(
            "// UI48 ENV3 (§7.10): the props a newly mounted root starts with -- the\n",
            "// runtime's, checked and mapped to QML names exactly as at startup. Throws,\n",
            "// as startup does, when a required prop is missing.\n",
            "static QVariantMap mosaicLayoutProps(QQuickView &, MosaicHost &host)\n",
            "{\n",
            "  auto properties = host.propsRequired();\n",
            "  properties.insert(QStringLiteral(\"mosaicHost\"), QVariant::fromValue(static_cast<QObject *>(&host)));\n",
            "  return properties;\n",
            "}\n\n",
        ));
    } else {
        out.push_str(concat!(
            "// UI48 ENV3 (§7.10): the props a newly mounted root starts with -- what the\n",
            "// root it replaces shows. Every layout of a component has the same slots\n",
            "// (a variant changes the layout, never the interface), so each slot's value\n",
            "// is carried across unchanged.\n",
            "static QVariantMap mosaicLayoutProps(QQuickView &view, MosaicHost &host)\n",
            "{\n",
            "  const QStringList slotProperties{\n",
        ));
        // Each name was already checked to be a safe identifier when the
        // root's `property` declarations were emitted, before this file.
        for slot in slots {
            writeln!(
                out,
                "      QStringLiteral(\"{}\"),",
                to_camel_case_first_lower(&slot.name)
            )
            .unwrap();
        }
        out.push_str(concat!(
            "  };\n",
            "  QVariantMap properties;\n",
            "  if (auto *root = view.rootObject()) {\n",
            "    for (const auto &name : slotProperties) {\n",
            "      const auto value = root->property(name.toUtf8().constData());\n",
            "      if (value.isValid()) properties.insert(name, value);\n",
            "    }\n",
            "  }\n",
            "  properties.insert(QStringLiteral(\"mosaicHost\"), QVariant::fromValue(static_cast<QObject *>(&host)));\n",
            "  return properties;\n",
            "}\n\n",
        ));
    }
    out.push_str(concat!(
        "// Create `source`'s root in the view, starting from `properties`.\n",
        "static void mosaicMountLayout(QQuickView &view, const QUrl &source, QVariantMap properties)\n",
        "{\n",
    ));
    if shell_tables > 0 {
        out.push_str(concat!(
            "  if (mosaicLayoutTakesTableModels(source)) {\n",
            "    properties.insert(QStringLiteral(\"mosaicNativeTableModels\"), view.property(\"mosaicNativeTableModels\"));\n",
            "  }\n",
        ));
    }
    out.push_str(concat!(
        "  view.setInitialProperties(properties);\n",
        "  view.setSource(source);\n",
        "}\n\n",
        "// Show the layout `environment` selects, if another is showing.\n",
        "//\n",
        "// The new root is created afresh with the props the old one showed; the\n",
        "// app's state lives in the runtime, so nothing is lost but the old root's\n",
        "// own QML state. It runs from a timer the observer starts (never inside\n",
        "// the signal that noticed the change), and nothing here throws: a\n",
        "// root that cannot get its props (a required prop the runtime no longer\n",
        "// provides) or cannot load leaves the window on the layout it was showing,\n",
        "// and the reason is logged.\n",
        "static void mosaicSwitchLayout(QQuickView &view, MosaicHost &host, const QVariantMap &environment)\n",
        "{\n",
        "  const QUrl showing = view.source();\n",
        "  const QUrl selected = mosaicLayoutUrl(environment);\n",
        "  if (selected == showing || !mosaicIsLayoutRoot(showing)) return;\n",
        "  QVariantMap properties;\n",
        "  try {\n",
        "    properties = mosaicLayoutProps(view, host);\n",
        "  } catch (const std::exception &exception) {\n",
        "    qWarning().noquote() << \"host error: Mosaic kept its layout:\" << exception.what();\n",
        "    return;\n",
        "  }\n",
        "  mosaicMountLayout(view, selected, properties);\n",
        "  if (view.status() != QQuickView::Ready || view.rootObject() == nullptr) {\n",
        "    qWarning().noquote() << \"host error: Mosaic could not mount\" << selected.toString()\n",
        "                         << \"and kept its layout\";\n",
        "    mosaicMountLayout(view, showing, properties);\n",
        "  }\n",
        "  if (view.rootObject() != nullptr) host.attach(view.rootObject());\n",
        "}\n\n",
    ));
    out
}

/// The ENV4 observer (§7.6), and with layout variants the selector between
/// its colour-scheme helper and the observer itself, whose reports also
/// switch the root (§7.10). `layout_block` empty gives exactly
/// [`ENVIRONMENT_OBSERVER_CPP`].
///
/// The switch is **deferred**, never made inside the signal that noticed the
/// change. Swapping the view's source deletes the old root, and the
/// observer runs from `QWindow::widthChanged` / `heightChanged` and the
/// colour-scheme signal: if QML ever resized its own window, the root being
/// deleted would still be on the stack. So each report only starts one
/// zero-interval timer owned by the host:
///
/// ```text
///   resize ─► report ─► reportEnvironment (answer applied to the root shown)
///               └─► layoutSwitch->start(0)  (already pending? nothing more)
///   event loop ─► layoutSwitch fires ─► settling? wait 100 ms and retry
///                                    └─► re-read the window ─► mosaicSwitchLayout
/// ```
///
/// A burst of resize ticks coalesces into one switch, which reads the window
/// as it is when it fires rather than as it was at the first tick. Nothing is
/// lost by switching after the report: the new root starts from the props
/// the old one shows, which by then include the report's answer.
fn environment_observer_cpp(layout_block: &str) -> String {
    if layout_block.is_empty() {
        return ENVIRONMENT_OBSERVER_CPP.to_string();
    }
    const OBSERVER: &str = "// UI48 ENV4 (§7.6): report the window's environment now";
    const LAMBDA: &str = "  const auto report = [&view, &host, retry]() {\n";
    const SWITCHING_LAMBDA: &str = concat!(
        "  // UI48 ENV3 (§7.10): the layout switch, deferred to the event loop and\n",
        "  // coalesced -- never inside the signal that noticed the change, because\n",
        "  // swapping the view's source deletes the root that may be on the stack.\n",
        "  auto *layoutSwitch = new QTimer(&host);\n",
        "  layoutSwitch->setSingleShot(true);\n",
        "  QObject::connect(layoutSwitch, &QTimer::timeout, &host, [&view, &host, layoutSwitch]() {\n",
        "    if (host.isSettling()) {\n",
        "      layoutSwitch->start(100);\n",
        "      return;\n",
        "    }\n",
        "    mosaicSwitchLayout(\n",
        "        view, host,\n",
        "        MosaicHost::environmentReport(view.width(), view.height(), mosaicPrefersDark()));\n",
        "  });\n",
        "  const auto report = [&view, &host, retry, layoutSwitch]() {\n",
    );
    const REPORT: &str = concat!(
        "    const auto response = host.reportEnvironment(\n",
        "        MosaicHost::environmentReport(view.width(), view.height(), mosaicPrefersDark()));\n",
    );
    const SWITCHING_REPORT: &str = concat!(
        "    // UI48 ENV3 (§7.10): show the layout this environment selects, once the\n",
        "    // event loop is back.\n",
        "    if (!layoutSwitch->isActive()) layoutSwitch->start(0);\n",
        "    const auto response = host.reportEnvironment(\n",
        "        MosaicHost::environmentReport(view.width(), view.height(), mosaicPrefersDark()));\n",
    );
    let at = ENVIRONMENT_OBSERVER_CPP
        .find(OBSERVER)
        .expect("the observer follows its colour-scheme helper");
    let (head, observer) = ENVIRONMENT_OBSERVER_CPP.split_at(at);
    assert_eq!(observer.matches(LAMBDA).count(), 1, "one report lambda in the observer");
    assert_eq!(observer.matches(REPORT).count(), 1, "one report in the observer");
    format!(
        "{head}{layout_block}{}",
        observer
            .replacen(LAMBDA, SWITCHING_LAMBDA, 1)
            .replacen(REPORT, SWITCHING_REPORT, 1)
    )
}

/// The first mount's source line in a shell with layout variants: the root
/// the window's environment selects at startup, through the same functions
/// every later report uses.
const LAYOUT_STARTUP_URL: &str = "mosaicLayoutUrl(MosaicHost::environmentReport(view.width(), view.height(), mosaicPrefersDark()))";

fn push_offscreen_font_fallback(out: &mut String, indent: &str) {
    out.push_str(indent);
    out.push_str("if (QGuiApplication::platformName() == QStringLiteral(\"offscreen\")\n");
    out.push_str(indent);
    out.push_str("    && app.font().family() == QStringLiteral(\"Sans Serif\")) {\n");
    out.push_str(indent);
    out.push_str("  QFont fallbackFont = app.font();\n");
    out.push_str(indent);
    out.push_str("  fallbackFont.setFamilies({});\n");
    out.push_str(indent);
    out.push_str("  fallbackFont.setStyleHint(QFont::SansSerif);\n");
    out.push_str(indent);
    out.push_str("  app.setFont(fallbackFont);\n");
    out.push_str(indent);
    out.push_str("}\n");
}

fn build_main_cpp(
    name: &str,
    module_name: &str,
    slots: &[SlotDecl],
    native_table_count: usize,
    require_runtime: bool,
    slot_values: &HashMap<String, String>,
    layout_variants: &[LayoutChoice],
) -> String {
    let module_name_slash = module_name.replace('.', "/");
    // UI48 §7.10: with layout variants the shell allocates table models for
    // whichever root is showing, and chooses that root at startup and on
    // every report. Without them `has_layouts` is false, `shell_tables` is
    // the default's own count, and every line below is what it always was.
    let has_layouts = !layout_variants.is_empty();
    let shell_tables = shell_native_table_count(native_table_count, layout_variants);
    let selector = if has_layouts {
        layout_selector_cpp(name, &module_name_slash, native_table_count, layout_variants)
    } else {
        String::new()
    };
    let mount = if has_layouts {
        layout_mount_cpp(slots, require_runtime, shell_tables)
    } else {
        String::new()
    };
    let native_table_count = shell_tables;
    let mut out = String::new();
    out.push_str(BANNER_CPP);
    if require_runtime {
        out.push_str("#include \"MosaicHost.h\"\n\n");
        out.push_str("#include <QApplication>\n");
        push_native_table_model_includes(&mut out, native_table_count);
        out.push_str("#include <QDebug>\n");
        out.push_str("#include <QFont>\n");
        out.push_str("#include <QGuiApplication>\n");
        out.push_str("#include <QQuickItem>\n");
        out.push_str("#include <QQuickStyle>\n");
        out.push_str("#include <QQuickView>\n");
        out.push_str("#include <QStringList>\n");
        out.push_str("#include <QUrl>\n");
        out.push_str("#include <QVariantMap>\n");
        out.push_str("#include <QtGlobal>\n\n");
        out.push_str("#include <cstdlib>\n");
        out.push_str("#include <stdexcept>\n\n");
        push_native_table_model_class(&mut out, native_table_count);
        out.push_str(&environment_observer_cpp(&format!("{selector}{mount}")));
        out.push_str("int main(int argc, char *argv[])\n{\n");
        out.push_str("  if (qEnvironmentVariableIsEmpty(\"QT_QUICK_CONTROLS_STYLE\")) {\n");
        out.push_str("    QQuickStyle::setStyle(QStringLiteral(\"Basic\"));\n  }\n");
        out.push_str("  QApplication app(argc, argv);\n\n");
        push_offscreen_font_fallback(&mut out, "  ");
        out.push('\n');
        out.push_str("  try {\n");
        out.push_str("    MosaicHost::registerTypes();\n");
        out.push_str("    MosaicHost mosaicHost;\n");
        out.push_str("    mosaicHost.requireRuntime();\n");
        out.push_str("    const QVariantMap slotNames{\n");
        for slot in slots {
            writeln!(
                out,
                "      {{QStringLiteral(\"{}\"), QStringLiteral(\"{}\")}},",
                slot.name,
                to_camel_case_first_lower(&slot.name)
            )
            .unwrap();
        }
        out.push_str("    };\n");
        out.push_str("    const QStringList requiredProps{\n");
        for slot in slots
            .iter()
            .filter(|slot| slot.required && slot.default.is_none())
        {
            writeln!(out, "      QStringLiteral(\"{}\"),", slot.name).unwrap();
        }
        out.push_str("    };\n");
        out.push_str("    mosaicHost.configureRequiredProps(slotNames, requiredProps);\n\n");
        out.push_str("    QQuickView view;\n");
        out.push_str("    view.setResizeMode(QQuickView::SizeRootObjectToView);\n");
        writeln!(out, "    view.setTitle(QStringLiteral(\"{name}\"));").unwrap();
        out.push_str("    view.resize(1100, 800);\n");
        push_native_table_model_setup(&mut out, "    ", native_table_count);
        if has_layouts {
            // UI48 §7.10: the first root is mounted exactly as every later one
            // is -- the layout the window's environment selects, with the
            // runtime's props -- and the table models are kept on the view
            // for the roots mounted after it.
            if native_table_count > 0 {
                out.push_str("    view.setProperty(\"mosaicNativeTableModels\", mosaicNativeTableModels);\n");
            }
            out.push_str("    // UI48 ENV3 (§7.10): the layout the window's environment selects.\n");
            writeln!(
                out,
                "    mosaicMountLayout(view, {LAYOUT_STARTUP_URL},\n                      mosaicLayoutProps(view, mosaicHost));"
            )
            .unwrap();
        } else {
            out.push_str("    auto initialProperties = mosaicHost.propsRequired();\n");
            out.push_str("    initialProperties.insert(QStringLiteral(\"mosaicHost\"), QVariant::fromValue(static_cast<QObject *>(&mosaicHost)));\n");
            if native_table_count > 0 {
                out.push_str("    initialProperties.insert(QStringLiteral(\"mosaicNativeTableModels\"), mosaicNativeTableModels);\n");
            }
            out.push_str("    view.setInitialProperties(initialProperties);\n");
            writeln!(
                out,
                "    const QUrl url(QStringLiteral(\"qrc:/qt/qml/{module_name_slash}/{name}.qml\"));"
            )
            .unwrap();
            out.push_str("    view.setSource(url);\n");
        }
        out.push_str(
            "    if (view.status() != QQuickView::Ready || view.rootObject() == nullptr) {\n",
        );
        out.push_str("      throw std::runtime_error(\"native-complete could not instantiate the generated QML root\");\n    }\n");
        out.push_str("    mosaicHost.attach(view.rootObject());\n");
        out.push_str("    mosaicObserveEnvironment(view, mosaicHost);\n");
        out.push_str("    view.show();\n");
        out.push_str("    return app.exec();\n");
        out.push_str("  } catch (const std::exception &exception) {\n");
        out.push_str("    qCritical().noquote() << exception.what();\n");
        out.push_str("    return EXIT_FAILURE;\n  }\n}\n");
        push_main_moc(&mut out, native_table_count);
        return out;
    }
    out.push_str("#include <QApplication>\n");
    push_native_table_model_includes(&mut out, native_table_count);
    out.push_str("#include <QFont>\n");
    out.push_str("#include <QGuiApplication>\n");
    out.push_str("#include <QMetaObject>\n");
    out.push_str("#include <QObject>\n");
    out.push_str("#include <QQuickItem>\n");
    out.push_str("#include <QQuickStyle>\n");
    out.push_str("#include <QQuickView>\n");
    out.push_str("#include <QUrl>\n");
    out.push_str("#include <QVariant>\n");
    out.push_str("#include <QtGlobal>\n\n");
    out.push_str("#if __has_include(\"MosaicHost.h\")\n");
    out.push_str("#include \"MosaicHost.h\"\n");
    out.push_str("#define MOSAIC_HAS_HOST 1\n");
    out.push_str("#else\n");
    out.push_str("#define MOSAIC_HAS_HOST 0\n");
    out.push_str("#endif\n\n");
    push_native_table_model_class(&mut out, native_table_count);
    // UI48 §7.10: the selector needs no host, so it sits outside the guard
    // (a host-less build mounts the default); mounting and switching do.
    out.push_str(&selector);
    out.push_str("#if MOSAIC_HAS_HOST\n");
    out.push_str(&environment_observer_cpp(&mount));
    out.push_str("#endif\n");
    out.push_str("int main(int argc, char *argv[])\n");
    out.push_str("{\n");
    out.push_str("  if (qEnvironmentVariableIsEmpty(\"QT_QUICK_CONTROLS_STYLE\")) {\n");
    out.push_str("    QQuickStyle::setStyle(QStringLiteral(\"Basic\"));\n");
    out.push_str("  }\n");
    out.push_str("  QApplication app(argc, argv);\n");
    push_offscreen_font_fallback(&mut out, "  ");
    out.push_str("#if MOSAIC_HAS_HOST\n");
    out.push_str("  MosaicHost::registerTypes();\n");
    out.push_str("#endif\n");
    out.push_str("  QQuickView view;\n");
    out.push_str("  view.setResizeMode(QQuickView::SizeRootObjectToView);\n");
    writeln!(out, "  view.setTitle(QStringLiteral(\"{name}\"));").unwrap();
    out.push_str("  view.resize(1100, 800);\n\n");
    push_native_table_model_setup(&mut out, "  ", native_table_count);
    if has_layouts {
        // UI48 §7.10: the root is chosen before its initial properties are
        // built, because only some roots take the table models; and the
        // models are kept on the view for the roots mounted after it.
        if native_table_count > 0 {
            out.push_str("  view.setProperty(\"mosaicNativeTableModels\", mosaicNativeTableModels);\n");
        }
        out.push_str("  // UI48 ENV3 (§7.10): the layout the window's environment selects. Without\n");
        out.push_str("  // the host there is no environment to read, so the default layout.\n");
        out.push_str("#if MOSAIC_HAS_HOST\n");
        writeln!(out, "  const QUrl url({LAYOUT_STARTUP_URL});").unwrap();
        out.push_str("#else\n");
        writeln!(
            out,
            "  const QUrl url(QStringLiteral(\"qrc:/qt/qml/{module_name_slash}/{name}.qml\"));"
        )
        .unwrap();
        out.push_str("#endif\n");
    }
    // Fixture values reach the component the same way the table models do --
    // as initial properties on the view, set from the shell. Writing them into
    // the component .qml instead would make the reusable artifact differ per
    // story (#14459).
    let fixture_lines = fixture_initial_property_lines(slots, slot_values);
    if native_table_count > 0 || !fixture_lines.is_empty() {
        out.push_str("  QVariantMap initialProperties;\n");
        if native_table_count > 0 && has_layouts {
            out.push_str("  if (mosaicLayoutTakesTableModels(url)) {\n");
            out.push_str("    initialProperties.insert(QStringLiteral(\"mosaicNativeTableModels\"), mosaicNativeTableModels);\n");
            out.push_str("  }\n");
        } else if native_table_count > 0 {
            out.push_str("  initialProperties.insert(QStringLiteral(\"mosaicNativeTableModels\"), mosaicNativeTableModels);\n");
        }
        for line in &fixture_lines {
            out.push_str(line);
        }
        out.push_str("  view.setInitialProperties(initialProperties);\n\n");
    }
    if !has_layouts {
        out.push_str("  // Load the Item component into a visible Qt Quick view from the\n");
        out.push_str("  // embedded module. The qrc:// path is set up by qt_add_qml_module in\n");
        writeln!(
            out,
            "  // CMakeLists.txt; the module URI is {module_name}, so the"
        )
        .unwrap();
        writeln!(
            out,
            "  // component resolves at qrc:/qt/qml/{module_name_slash}/{name}.qml."
        )
        .unwrap();
        writeln!(
            out,
            "  const QUrl url(QStringLiteral(\"qrc:/qt/qml/{module_name_slash}/{name}.qml\"));"
        )
        .unwrap();
    }
    out.push_str("  view.setSource(url);\n");
    out.push_str("  if (view.status() != QQuickView::Ready || view.rootObject() == nullptr) {\n");
    out.push_str("    return -1;\n");
    out.push_str("  }\n\n");
    out.push_str("  QObject *root = view.rootObject();\n");
    out.push_str("#if MOSAIC_HAS_HOST\n");
    out.push_str("  MosaicHost mosaicHost;\n");
    out.push_str("  mosaicHost.attach(root);\n");
    out.push_str(
        "  root->setProperty(\"mosaicHost\", QVariant::fromValue(static_cast<QObject *>(&mosaicHost)));\n",
    );
    out.push_str("  QMetaObject::invokeMethod(root, \"applyMosaicResponse\",\n");
    out.push_str(
        "                            Q_ARG(QVariant, QVariant::fromValue(mosaicHost.props())));\n",
    );
    out.push_str("  mosaicObserveEnvironment(view, mosaicHost);\n");
    out.push_str("#endif\n\n");
    out.push_str("  view.show();\n");
    out.push_str("  return app.exec();\n");
    out.push_str("}\n");
    push_main_moc(&mut out, native_table_count);
    out
}

fn build_qmldir(name: &str, module_name: &str, layout_variants: &[LayoutChoice]) -> String {
    let mut qmldir = format!("{BANNER_QMLDIR}module {module_name}\n{name} 1.0 {name}.qml\n");
    // UI48 §7.10: each layout the shell can mount, under the type name the
    // CMake module gives it, so an `import "."` consumer sees the same types.
    for choice in layout_variants {
        let type_name = variant_type_name(name, &choice.variant)
            .expect("layout choices are validated before the project is built");
        writeln!(qmldir, "{type_name} 1.0 {name}.{}.qml", choice.variant).unwrap();
    }
    qmldir
}

fn build_qt_readme(name: &str, module_name: &str, require_runtime: bool) -> String {
    let runtime_note = if require_runtime {
        "\n## Native-complete runtime contract\n\nThis shell requires Mosaic's standard `MosaicHost.h/.cpp` binding and a loadable Rust application library. It validates every required MIL slot before QML construction and exits with an explicit error instead of showing sample state when the runtime contract is not satisfied.\n"
    } else {
        ""
    };
    format!(
        "{BANNER_MD}# {name} — Qt6 + CMake desktop shell\n\nAuto-generated by `mosaic-compile --backend qt --emit-project`.\n\n## Prerequisites\n\n- Qt6 ≥ 6.8 (install via the official installer or your package manager).\n- CMake ≥ 3.21.\n- A C++17 compiler (GCC ≥ 9, Clang ≥ 10, MSVC 2019+).\n\n## Build + run\n\n```sh\ncmake -B build\ncmake --build build\n./build/{name}            # macOS / Linux\nbuild\\\\{name}.exe          # Windows\n```\n\n## What's in this directory\n\n| File | Purpose |\n|---|---|\n| `{name}.qml` | The Mosaic-compiled QML component. |\n| `CMakeLists.txt` | CMake build definition. Pinned Qt6 + CMake versions per UI32 spec §3.6.3. |\n| `main.cpp` | `QGuiApplication` + `QQmlApplicationEngine` loading the component as root QML. |\n| `qmldir` | QML module descriptor. Module URI: `{module_name}`. |\n| `README.md` | This file. |\n\n## Editing\n\nEvery file except `{name}.qml` carries an AUTO-GENERATED banner. Re-running `mosaic-compile --emit-project` will overwrite them. To customise the shell, remove the banner from a file and rename or relocate it; the next `--emit-project` run will recreate the original at its original name without touching your forked copy.\n"
    )
    .replace(
        "`QGuiApplication` + `QQmlApplicationEngine` loading the component as root QML.",
        "`QGuiApplication` + `QQuickView` loading the component into a visible desktop window.",
    ) + runtime_note
}

// =====================================================================
// mosstyle inlining (UI28 §4.5 — the deferred work, now landed)
//
// The Qt emitter previously DROPPED the `StyleDef`: every `Box [part]`
// lowered to a bare, zero-size `Item { }`, so a VisiCalc-style grid
// collapsed to a black smudge (no width, no borders, no background, no
// alignment). The infrastructure below inlines the part styles so a
// styled `Box [cell]` becomes a fixed-size, bordered, background-filled
// `Rectangle` with its text aligned and coloured per the `.msl`.
//
// The shape mirrors the SwiftUI backend's `build_part_style_map` +
// per-property lowering (`mosaic_emit_swiftui::pipeline`), adapted to
// QML property names:
//
//   | mosstyle property      | QML property                              |
//   |------------------------|-------------------------------------------|
//   | background: #RRGGBB    | color: "#RRGGBB"  (on the Rectangle)      |
//   | border-width: Npx      | border.width: N                           |
//   | border-color: #RRGGBB  | border.color: "#RRGGBB"                   |
//   | height: Npx            | implicitHeight: N + Layout.preferredHeight|
//   | width: Npx             | implicitWidth: N                          |
//   | padding: Npx           | anchors.margins: N (on the inner Text)    |
//   | text-align: right      | horizontalAlignment: Text.AlignRight      |
//   | color: #RRGGBB         | color: "#RRGGBB"  (on the inner Text)     |
//   | font-family: monospace | font.family: "monospace"                  |
//   | font-size: Npx         | font.pixelSize: N                         |
//
// State blocks (`state selected { ... }` / `state editing { ... }`)
// drive the Rectangle's conditional `color:` and the inner Text's
// conditional `color:` via the `state-when-selected` /
// `state-when-editing` predicate Exprs already present on the
// `Box [cell]` node (e.g. `( r == selectedRow && c == selectedCol )`).
// =====================================================================

/// One mosstyle state selected by a model `one-of` slot (UI49).
#[derive(Debug)]
struct SlotStateStyle {
    cond_expr: String,
    state_key: String,
}

/// Map from a `part` name (or composite `{part}:{state}` key) to its
/// style props, plus the slot-owned state layers for each part.
#[derive(Debug)]
struct PartStyleMap {
    entries: HashMap<String, Vec<StyleProp>>,
    slot_states: HashMap<String, Vec<SlotStateStyle>>,
}

impl PartStyleMap {
    fn get(&self, key: &str) -> Option<&Vec<StyleProp>> {
        self.entries.get(key)
    }

    fn insert(&mut self, key: String, value: Vec<StyleProp>) -> Option<Vec<StyleProp>> {
        // #12022 -- tie this part's props to their address WHILE THEY EXIST.
        // `style_prop` can only record an address, and this vector is dropped
        // when the emit returns, so the name and the declared props have to be
        // captured here or the reads can never be attributed to a part.
        record_part_props(&key, &value);
        self.entries.insert(key, value)
    }

    fn contains_key(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }
}

/// Build a `part_name → props` map from a [`StyleDef`].
///
/// Two key shapes populate the map:
///   * Bare part name (`cell`) → that part's `base` props.
///   * Composite `{part}:{state}` (`cell:selected`) → that state
///     block's overriding props.
///
/// Empty `base` / `state` blocks are skipped so callers can rely on
/// `map.get(key).is_some()` as "the author wrote SOMETHING here".
/// Expand the CSS `border` shorthand into the longhands this emitter lowers.
///
/// `border : "1px solid #32463b"` reached NOTHING before this: every reader
/// asks for `border-width` / `border-color`, and nobody asked for `border`.
/// VisiCalc is the one product that authors the shorthand, and it rendered
/// with no borders at all on Qt -- no cell borders, no grid rules, no outline
/// on the formula field (#15255).
///
/// Expanded at the ONE point where a part's props are assembled, so every
/// existing reader picks it up and there is no second place to keep in step.
///
/// An explicit longhand always wins. `border: 1px solid red; border-color:
/// blue` keeps blue, because a declaration that names the edge it means is
/// more specific than one that does not.
///
/// A ZERO width expands to nothing at all. `border: 0px` means NO border, and
/// synthesising `border-width: 0` plus a colour would invite exactly the
/// defect #15248 just fixed in Compose, where a zero width asked for a
/// hairline rather than for nothing.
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
        } else if token.starts_with('#') || token.starts_with("rgb") {
            color.get_or_insert(token);
        } else if token.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            width.get_or_insert(token);
        } else {
            // A bare colour keyword (`red`), which is neither a length nor a
            // line style. Only claim it if nothing else has taken the slot.
            color.get_or_insert(token);
        }
    }

    // `border: none` and a zero width both mean NO border, so expand to
    // nothing rather than to a zero-width one. The declaration is still
    // HONOURED -- "draw nothing" is what it asked for -- so the shorthand is
    // dropped from the part rather than left to be reported as lost.
    let zero_width = width.is_some_and(|w| {
        w.trim_end_matches("px").parse::<f64>().is_ok_and(|n| n == 0.0)
    });
    if style == Some("none") || zero_width {
        props.retain(|p| p.name != "border");
        return;
    }

    let mut expanded = false;
    for (name, value) in [
        ("border-width", width),
        // Only a NON-solid style is worth synthesising. Qt draws solid and
        // nothing else, so `border-style: solid` would be a property no
        // reader wants -- and the drop reporter would dutifully record 15 of
        // them as lost, which is noise about a declaration the author never
        // wrote. A dashed or dotted style IS genuinely lost here, and saying
        // so is the report doing its job.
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

    // Desugared: the longhands now carry the meaning, so the shorthand is no
    // longer part of what this emitter was asked for. Left in place it would
    // be reported as a dropped property forever, because nothing reads
    // `border` by that name -- a permanent false positive about a border
    // that now renders.
    //
    // An UNPARSEABLE value expands to nothing and is deliberately kept, so
    // the reporter still flags it. That is a real loss and should be visible.
    if expanded {
        props.retain(|p| p.name != "border");
    }
}

fn build_part_style_map(style: &StyleDef) -> PartStyleMap {
    let mut out = PartStyleMap {
        entries: HashMap::with_capacity(style.parts.len()),
        slot_states: HashMap::new(),
    };
    for part in &style.parts {
        if !part.base.is_empty() {
            let mut base = part.base.clone();
            expand_border_shorthand(&mut base);
            out.insert(part.name.clone(), base);
        }
        for state in &part.states {
            if !state.props.is_empty() {
                let key = format!("{}:{}", part.name, state.state);
                let mut props = state.props.clone();
                expand_border_shorthand(&mut props);
                out.insert(key, props);
            }
        }
    }
    out
}

/// Attach style states owned by `one-of` slots in model declaration order.
/// Later slots become higher-precedence nested QML conditions.
fn populate_slot_state_styles(
    part_styles: &mut PartStyleMap,
    style: &StyleDef,
    slots: &[SlotDecl],
) {
    for part in &style.parts {
        let mut owned = Vec::new();
        for slot in slots {
            let slot_ident = to_camel_case_first_lower(&slot.name);
            if !is_safe_identifier(&slot_ident) {
                continue;
            }
            for state in part
                .states
                .iter()
                .filter(|state| state.slot.as_deref() == Some(slot.name.as_str()))
            {
                let state_key = format!("{}:{}", part.name, state.state);
                if !part_styles.contains_key(&state_key) {
                    continue;
                }
                // UI57 -- a bool slot activates by truthiness. `property
                // bool disabled` compared against a string is always false in
                // QML's strict equality.
                let cond_expr = if state.slot_is_bool {
                    format!("({slot_ident})")
                } else {
                    format!(
                        "({slot_ident} === \"{}\")",
                        escape_qml_string(&state.state)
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

/// Shared, read-only context threaded through the whole layout walker.
///
/// Bundling these into one struct keeps the per-emitter signatures
/// stable (a single `&EmitCtx` argument) instead of growing a fresh
/// parameter for every cross-cutting concern.
#[derive(Clone)]
struct EmitCtx<'a> {
    /// The component's declared emits — used to pick signal arities.
    emits: &'a [EmitDecl],
    /// Stable per-component allocation from MIL emit names to QML member names.
    /// Reserved words and collisions are escaped once, then every declaration,
    /// handler, and primitive callback reuses the same allocation.
    signal_names: &'a HashMap<String, String>,
    /// The inlined part-style map (empty when the `.msl` declares no parts).
    part_styles: &'a PartStyleMap,
    /// camelCased identifier of the host's column-widths slot (e.g.
    /// `columnWidths`), discovered from a `HostTableColGroup`. `None`
    /// disables per-cell width threading.
    col_widths_slot: Option<String>,
    /// Index identifier of the nearest enclosing `For` (e.g. `c`, `ch`).
    /// Combined with `col_widths_slot` to produce
    /// `Layout.preferredWidth: columnWidths[<idx>]` on table cells.
    enclosing_index: Option<String>,
    /// Item identifier of the nearest enclosing `For` (e.g. `item`,
    /// `option`). Row buttons use this for single text-like signal
    /// payloads.
    enclosing_item: Option<String>,
    /// Text styling (colour / alignment / font / padding) inherited from
    /// the nearest enclosing styled cell `Box`. Applied to descendant
    /// `Text` / `TextInput` so the cell's value renders aligned and
    /// coloured even though it lives several levels deep (inside an
    /// `If`/`Else` `Loader`). `None` outside a styled cell.
    text_style: Option<CellTextStyle>,
    /// Table-level inherited defaults (from the enclosing `HostTable`'s
    /// `sheet` part). CSS cascades `background` / `color` / `font-*` from
    /// the table down to each cell; a `Box [cell]` whose own part omits
    /// these falls back to the sheet's value so an unselected cell gets
    /// the sheet background and the cell text gets the sheet colour /
    /// font rather than QML's bare defaults (white box, black text).
    inherited: InheritedStyle,
    /// True when the next-emitted children are the DIRECT body of a styled
    /// cell `Rectangle`. Such children (an `If`/`Else` pair lowering to
    /// `Loader`s, or a plain `Text`) must `anchors.fill: parent` so they
    /// occupy the whole fixed-size cell rather than collapsing to their
    /// own content size (which also avoids a `Text.fill` anchor loop
    /// against a content-sized `Loader`). Cleared one level down.
    cell_fill_children: bool,
    /// Monotonic ids for generated drag-source/target QML objects. MIL has no
    /// way to author a QML `id`, so this namespace cannot collide with slots,
    /// emits, part names, or expressions.
    next_drag_id: Rc<Cell<usize>>,
    /// Monotonic index into the native table-model list installed by the
    /// generated Qt shell. Only canonical dynamic HostTable shapes consume an
    /// index; unsupported shapes retain the structural fallback.
    next_table_id: Rc<Cell<usize>>,
    /// Monotonic id counter for `elevation`-shadowed elements (UI41, #12028
    /// item 1) — every `MultiEffect { source: <id> }` sibling needs its
    /// source item to carry a unique `id:`, and MIL/moslayout has no way to
    /// author one, so this namespace is synthesized the same way
    /// `next_drag_id`/`next_table_id` already are.
    next_elevation_id: Rc<Cell<usize>>,
    /// Monotonic id counter for the direct children of a styled `Box`
    /// (UI21 §2.2, rule 6). The box reads each child's implicit size by
    /// id, and MIL has no way to author one. A counter of its own, rather
    /// than [`next_elevation_id`]'s, keeps every `mosaicElevation<N>` /
    /// `mosaicContent<N>` id that existed before this rule unchanged.
    next_box_child_id: Rc<Cell<usize>>,
    /// Literal `group:` value → synthesized `ButtonGroup` QML id
    /// (`#13007`), for every group value shared by 2+ `HostRadio`s
    /// anywhere in the component. Computed once in `from_pipeline` via
    /// [`collect_radio_group_counts`] before the tree walk begins.
    radio_group_slugs: &'a HashMap<String, String>,
}

/// Table-level style defaults that cascade down to cells (the `sheet`
/// part's `background` / `color` / `font-family` / `font-size`).
#[derive(Clone, Default)]
struct InheritedStyle {
    background: Option<String>,
    color: Option<String>,
    font_family_mono: bool,
    font_pixel_size: Option<String>,
    font_binding: Option<LayoutPropValue>,
}

impl<'a> EmitCtx<'a> {
    /// A child context that descends into a `For` carrying its item/index bindings.
    fn with_for(&self, item: String, index: Option<String>) -> Self {
        EmitCtx {
            enclosing_item: Some(item),
            enclosing_index: index.or_else(|| self.enclosing_index.clone()),
            ..self.clone()
        }
    }

    /// A child context carrying a cell's resolved text style (and
    /// clearing the enclosing index so a nested table doesn't inherit a
    /// stale width binding).
    fn with_text_style(&self, ts: Option<CellTextStyle>) -> Self {
        EmitCtx {
            text_style: ts,
            ..self.clone()
        }
    }
}

/// Resolved text styling pulled from a cell part's props (+ its
/// `selected` state). Applied to the inner `Text` / `TextInput` of a
/// styled cell so the value aligns and colours correctly.
#[derive(Clone, Default)]
struct CellTextStyle {
    /// Whether descendant text should fill its immediate parent. Styled table
    /// cells need this geometry; ordinary container typography inheritance
    /// must leave a Row/Column child's layout untouched.
    fill_parent: bool,
    /// QML expression for the text `color:` — a literal `"#RRGGBB"` or a
    /// conditional `(<selected-pred>) ? "#fff" : "#ccc"`.
    color: Option<String>,
    /// `Text.AlignLeft` / `Text.AlignHCenter` / `Text.AlignRight`.
    horizontal_alignment: Option<&'static str>,
    /// True when `font-family: monospace`.
    font_family_mono: bool,
    /// Integer `font.pixelSize` value.
    font_pixel_size: Option<String>,
    /// Whether the descendant text uses a bold Qt font weight.
    font_bold: Option<bool>,
    /// Whether descendant text should stay on one line and elide at its
    /// available width. This travels with inherited typography because QML
    /// containers do not expose text-overflow or white-space properties.
    single_line_elide: bool,
    font_binding: Option<LayoutPropValue>,
    /// Inner content inset, from `padding: Npx`.
    padding: Option<String>,
}

impl CellTextStyle {
    fn is_empty(&self) -> bool {
        self.color.is_none()
            && self.horizontal_alignment.is_none()
            && !self.font_family_mono
            && self.font_pixel_size.is_none()
            && self.font_bold.is_none()
            && !self.single_line_elide
            && self.font_binding.is_none()
            && self.padding.is_none()
    }
}

/// Strip a trailing `px` and validate the remainder is a clean numeric
/// length (`digits`, optional `.`, optional leading `-`). Returns `None`
/// for `100%`, `auto`, `calc(...)`, etc. — values with no clean QML
/// numeric analog. This is also the security gate: only well-formed
/// numbers ever reach a QML attribute position.
fn qml_px_or_none(v: &str) -> Option<String> {
    let stripped = v.trim().strip_suffix("px").unwrap_or(v.trim());
    // The character-set check alone admitted `1.2.3`, `-` and `--`: inside the
    // allowed alphabet, so unable to inject, but not numbers either. That was
    // survivable while the result only ever landed in `radius: 1.2.3`, where
    // the broken QML is one line and a human reads it immediately. It stopped
    // being survivable when these values gained a second home inside a
    // conditional expression, so the parse is now the check. Verified to
    // change nothing: loose and strict produce byte-identical output for all
    // four product programs and the toolkit package.
    stripped.parse::<f64>().ok().filter(|n| n.is_finite())?;
    Some(stripped.to_string())
}

fn font_size_prop(node: &LayoutNode) -> Option<&LayoutPropValue> {
    node.props.iter().find(|p| p.name == "font-size").map(|p| &p.value)
}

/// Native typography capability shared with degradation analysis.
pub fn has_native_font_size(node: &LayoutNode) -> bool {
    if !matches!(node.tag.as_str(), "Text" | "HostInput" | "HostButton" | "HostTable") { return false; }
    match font_size_prop(node) {
        Some(LayoutPropValue::Number(n)) => n.is_finite() && *n > 0.0 && (1.0..=f64::from(i32::MAX)).contains(&n.round()),
        Some(LayoutPropValue::SlotRef(slot)) => is_safe_identifier(&to_camel_case_first_lower(slot)),
        _ => false,
    }
}

fn validate_typography(node: &LayoutNode) -> Result<(), PipelineEmitError> {
    if font_size_prop(node).is_some() && !has_native_font_size(node) {
        return Err(PipelineEmitError::InvalidTypography(format!("{} requires a valid numeric font-size literal or slot on a supported text primitive", node.tag)));
    }
    for child in &node.children { validate_typography(child)?; }
    Ok(())
}

/// Conditional native Binding restores the previous binding/value, including
/// the platform default font, when a live value becomes invalid.
fn typography_lines(node: &LayoutNode, ctx: &EmitCtx) -> Vec<String> {
    let own = node.part_name.as_deref().and_then(|p| ctx.part_styles.get(p))
        .and_then(|props| style_prop(props, "font-size")).and_then(qml_font_pixel_size);
    let inherited = match &ctx.text_style {
        Some(text) => text.font_binding.as_ref(),
        None => ctx.inherited.font_binding.as_ref(),
    };
    let binding = font_size_prop(node).or_else(|| if own.is_none() { inherited } else { None });
    let Some(binding) = binding else { return Vec::new(); };
    let value = match binding {
        LayoutPropValue::Number(n) => n.to_string(),
        LayoutPropValue::SlotRef(slot) => format!("mosaicRoot.{}", to_camel_case_first_lower(slot)),
        _ => return Vec::new(), // rejected by validate_typography
    };
    let valid = format!("typeof {value} === \"number\" && isFinite({value}) && {value} > 0 && Math.round({value}) >= 1 && Math.round({value}) <= 2147483647");
    let mut lines = Vec::new();
    let fallback = own.or_else(|| ctx.text_style.as_ref().and_then(|text| text.font_pixel_size.clone())).or_else(|| ctx.inherited.font_pixel_size.clone());
    if let Some(size) = fallback { lines.push(format!("font.pixelSize: {size}")); }
    lines.push(format!("Binding on font.pixelSize {{ when: {valid}; value: ({valid}) ? Math.round({value}) : 1; restoreMode: Binding.RestoreBindingOrValue }}"));
    lines
}

/// Lower an MSL font size to Qt's integer-only `font.pixelSize` type.
///
/// MSL and the other native backends allow fractional font sizes. Qt's pixel
/// property does not, so round to the nearest positive pixel at this backend
/// boundary instead of emitting QML that compiles but fails when loaded.
fn qml_font_pixel_size(v: &str) -> Option<String> {
    let value = qml_px_or_none(v)?.parse::<f64>().ok()?;
    let rounded = value.round();
    if !(1.0..=f64::from(i32::MAX)).contains(&rounded) {
        return None;
    }
    Some(format!("{rounded:.0}"))
}

/// Validate a CSS-ish colour value as a `#RGB` / `#RRGGBB` hex literal
/// and return it normalised to `#RRGGBB`. Returns `None` for anything
/// else (named colours, `rgba(...)`, etc.) — those have no guaranteed-
/// safe inline QML form here, so we skip them rather than risk emitting
/// an attacker-controlled token into a QML string. Hex-only is the
/// security gate: the output is always `#` + 6 hex digits.
fn qml_hex_color_or_none(v: &str) -> Option<String> {
    let body = v.trim().strip_prefix('#')?;
    let expanded: String = if body.len() == 3 && body.chars().all(|c| c.is_ascii_hexdigit()) {
        body.chars().flat_map(|c| [c, c]).collect()
    } else if body.len() == 6 && body.chars().all(|c| c.is_ascii_hexdigit()) {
        body.to_string()
    } else {
        return None;
    };
    Some(format!("#{}", expanded.to_ascii_lowercase()))
}

/// Map a CSS `text-align` keyword to its QML `Text.Align*` enum.
fn qml_text_align(v: &str) -> Option<&'static str> {
    match v.trim() {
        "left" | "start" => Some("Text.AlignLeft"),
        "center" => Some("Text.AlignHCenter"),
        "right" | "end" => Some("Text.AlignRight"),
        _ => None,
    }
}

thread_local! {
    /// Property names the emitter ASKED FOR, keyed by the identity of the
    /// props slice it asked against. `None` -- the value during every
    /// ordinary emit -- means recording is off and reads cost one branch.
    ///
    /// Keyed by address rather than by part name because [`style_prop`]
    /// never learns a part name: it is handed a slice. Each part's props
    /// live in one `Vec<StyleProp>` owned by [`PartStyleMap`] for the whole
    /// emit, so the vector's address identifies the part unambiguously
    /// while that map is alive -- which is exactly the window in which
    /// recording is armed.
    static STYLE_READS: RefCell<Option<HashMap<usize, HashSet<String>>>> =
        const { RefCell::new(None) };
}

/// Arms style-read recording for as long as it is held (#12022).
///
/// `Drop` disarms even if the emit panics, so a failed emit cannot leave
/// recording on for whatever this thread does next.
struct StyleReadRecorder;

impl StyleReadRecorder {
    fn arm() -> Self {
        // Nesting would clobber the outer recording and hand it back empty,
        // reporting "nothing dropped" for a component never measured -- the
        // silent zero this feature exists to abolish. Nothing in-tree
        // re-enters, so this is a tripwire on a future caller.
        debug_assert!(
            STYLE_READS.with(|reads| reads.borrow().is_none()),
            "style-read recording is already armed; nesting would silently \
             empty the outer recording",
        );
        STYLE_READS.with(|reads| *reads.borrow_mut() = Some(HashMap::new()));
        PART_PROPS.with(|parts| *parts.borrow_mut() = Some(Vec::new()));
        StyleReadRecorder
    }

    /// The reads observed since arming, by props-slice address.
    fn take(&self) -> HashMap<usize, HashSet<String>> {
        STYLE_READS
            .with(|reads| reads.borrow_mut().take())
            .unwrap_or_default()
    }

    /// The parts captured since arming, with their declared props.
    fn take_parts(&self) -> Vec<RecordedPart> {
        PART_PROPS
            .with(|parts| parts.borrow_mut().take())
            .unwrap_or_default()
    }
}

impl Drop for StyleReadRecorder {
    fn drop(&mut self) {
        STYLE_READS.with(|reads| *reads.borrow_mut() = None);
        PART_PROPS.with(|parts| *parts.borrow_mut() = None);
    }
}

/// The name recorded for a part whose node the emit rendered (UI21 §2.2,
/// rule 5). No CSS property can be spelled with parentheses, so it never
/// matches a declared property and is never itself reported.
const PART_REACHED: &str = "(reached)";

/// Properties only the *enclosing* layout can consume (UI21 §2.2, rule 3).
///
/// They are reported from any rendered part, even one whose own lowering
/// asked about nothing. `flex-shrink`, `flex` and `align-self` belong here
/// too by the same argument; they join once their counts are re-measured
/// against every pinned gate.
const PARENT_OWNED_PROPERTIES: &[&str] = &["flex-grow"];

/// Note that the emit rendered a node carrying this part.
///
/// The drop reporter skips a part the emit never asked about, because
/// such a part was usually never rendered at all. But a rendered part whose
/// lowering simply ignores every one of its properties looked the same.
/// `content-scroll { flex-grow: 1 }` on a `HostScroll` was one: nothing in the
/// emit read it, so the lost `flex-grow` was missing from the report
/// (EN-6, #18477). Marking the part reached whenever its node is emitted
/// separates "not rendered" from "rendered, and every property dropped".
///
/// Today the reporter uses that distinction for
/// [`PARENT_OWNED_PROPERTIES`] only. Applied to every property, it surfaces
/// about seventy drops that are real but were never counted (a `HostLink`'s
/// whole part, for one), and every pinned gate would have to move with it.
fn record_part_reached(node: &LayoutNode, ctx: &EmitCtx) {
    if let Some(props) = part_style_props(node, ctx) {
        record_style_read(props, PART_REACHED);
    }
}

/// Note that the emitter asked `props` about `name`.
///
/// Records the name ASKED, not the property found. That is the whole
/// point: a property is dropped when nothing ever asked for it, and a
/// question with no answer ("is there a `border-radius`?") still proves the
/// emitter would have honoured one.
fn record_style_read(props: &[StyleProp], name: &str) {
    STYLE_READS.with(|reads| {
        if let Some(seen) = reads.borrow_mut().as_mut() {
            seen.entry(props.as_ptr() as usize)
                .or_default()
                .insert(name.to_string());
        }
    });
}

thread_local! {
    /// Each part's name and declared props, captured as [`PartStyleMap`]
    /// takes ownership of them, keyed the same way [`STYLE_READS`] keys its
    /// reads: by the address of the props vector.
    ///
    /// Needed because the vector is gone by the time anyone asks what was
    /// dropped -- the emit owns it and returns a `String`.
    static PART_PROPS: RefCell<Option<Vec<RecordedPart>>> = const { RefCell::new(None) };
}

/// One part's declared style, captured during a recorded emit.
struct RecordedPart {
    name: String,
    addr: usize,
    props: Vec<(String, String)>,
}

/// Note a part's declared props, if recording is armed.
fn record_part_props(name: &str, props: &[StyleProp]) {
    // Every empty `Vec` shares one aligned-dangling address, so recording them
    // would let a read against ANY empty slice mark ALL of them as reached.
    // They have nothing to report either way.
    if props.is_empty() {
        return;
    }
    let addr = props.as_ptr() as usize;
    PART_PROPS.with(|parts| {
        if let Some(seen) = parts.borrow_mut().as_mut() {
            // Re-declaring a part makes `insert` return the displaced vector,
            // which the caller drops -- and the allocator may hand that very
            // address to a later part. The earlier entry is dead by
            // definition: drop it, or its declared props get matched against
            // the LIVE part's reads and reported under the dead part's name.
            // #12022 ends in a hard gate, so that false positive would fail a
            // build over a property this emitter lowers correctly.
            seen.retain(|p| p.addr != addr);
            seen.push(RecordedPart {
                name: name.to_string(),
                addr,
                props: props
                    .iter()
                    .map(|p| (p.name.clone(), p.value.clone()))
                    .collect(),
            });
        }
    });
}

/// One authored style property the Qt emitter never looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DroppedStyleProperty {
    pub part: String,
    pub name: String,
    pub value: String,
    pub reason: String,
}

/// Every property, across every part, that Qt lowering drops (#12022).
///
/// Derived by running the REAL emit with read-recording armed and reporting
/// what nothing asked for -- not by diffing against a list of "properties Qt
/// supports". A hand-maintained list is wrong the first time someone adds an
/// arm and forgets to update it, and #12022 exists precisely because nobody
/// notices that kind of drift.
///
/// This is why the recording sits in [`style_prop`]: every style read in this
/// emitter funnels through that one function, so a property that gains support
/// tomorrow stops being reported the moment its `style_prop` call lands, with
/// no second place to update.
///
/// Until this existed Qt reported nothing, so an empty `styleDegradations`
/// meant "nobody looked" rather than "nothing was lost".
///
/// A failed emit yields no report rather than a wrong one: if the component
/// could not be emitted, nothing can be concluded about what its emit would
/// have read.
pub fn dropped_style_properties(
    interface: &MosmodelComponent,
    layout: &LayoutDef,
    style: &StyleDef,
) -> Vec<DroppedStyleProperty> {
    let recorder = StyleReadRecorder::arm();
    let emitted = from_pipeline_with_runtime_policy(interface, layout, style, false);
    let reads = recorder.take();
    let parts = recorder.take_parts();
    drop(recorder);
    if emitted.is_err() {
        return Vec::new();
    }

    let mut out: Vec<DroppedStyleProperty> = Vec::new();
    let mut seen: HashSet<(String, String)> = HashSet::new();
    for part in parts {
        // A part the emit NEVER ASKED ABOUT is not a lowering failure. It
        // means nothing in the layout rendered that part, so its properties
        // never had a chance to be dropped -- reporting them would blame the
        // emitter for a stylesheet entry the component simply does not use,
        // and #12022 ends in a HARD GATE where that false positive would fail
        // a build over properties the emitter handles perfectly well.
        //
        // Asking about even one property proves the emit reached this part,
        // and from there an unread property IS a genuine drop.
        let Some(asked) = reads.get(&part.addr) else {
            continue;
        };
        // UI21 §2.2, rule 5 -- a part that was rendered but never asked
        // about is still not trusted as reached for the node's OWN
        // properties: that broader report is its own, separately pinned
        // change. Only a parent-owned property is reported from it, because
        // whether the node's own lowering asked anything says nothing about
        // a property only the enclosing layout can consume.
        let only_rendered = asked.len() == 1 && asked.contains(PART_REACHED);
        for (name, value) in part.props {
            if asked.contains(&name) {
                continue;
            }
            if only_rendered && !PARENT_OWNED_PROPERTIES.contains(&name.as_str()) {
                continue;
            }
            if !seen.insert((part.name.clone(), name.clone())) {
                continue;
            }
            out.push(DroppedStyleProperty {
                reason: qt_drop_reason(&name).to_string(),
                part: part.name.clone(),
                name,
                value,
            });
        }
    }
    out.sort_by(|a, b| (&a.part, &a.name).cmp(&(&b.part, &b.name)));
    out
}

/// Why a property has no Qt lowering, in terms a reader can act on.
///
/// Generic text would make the report unreadable at the scale this reports
/// at. These are genuinely different problems: some want a QML property that
/// exists, some need the parent to lay out differently, and some have no QML
/// concept at all.
fn qt_drop_reason(name: &str) -> &'static str {
    match name {
        "box-shadow" => {
            "QML has no shadow property on Item; this needs a DropShadow effect \
             from Qt5Compat.GraphicalEffects or a hand-drawn Rectangle beneath"
        }
        "elevation" => {
            "only the supported Mosaic elevation tokens `raised` and `overlay` \
             lower to QtQuick.Effects.MultiEffect"
        }
        "transform" => "only a single finite rotate(Ndeg) lowers to centered Qt Item rotation",
        // UI21 §2.2, rule 3 -- what remains reported after the lowering.
        "flex-grow" => {
            "Qt lowers flex-grow only on a direct child of a Row or Column, \
             as Layout.fillWidth / Layout.fillHeight; inside If/Else/For, \
             under a Box or Stack, or with a negative value it has no \
             target, and Qt fills split space equally, so unequal ratios \
             between growing siblings are lost"
        }
        "flex-shrink" | "flex" => {
            "Qt distributes space with Layout.fillWidth / Layout.preferredWidth \
             inside a RowLayout or ColumnLayout, chosen where the child is \
             built rather than applied to a finished element"
        }
        "position" | "top" | "left" | "right" | "bottom" | "z-index" => {
            "QML positions with anchors or explicit x/y, which the parent owns; \
             a plain element cannot place itself"
        }
        "display" | "flex-direction" | "flex-wrap" => {
            "Qt expresses this through the container chosen (RowLayout, \
             ColumnLayout, Flow, GridLayout) rather than any property on one"
        }
        "border-style" | "border-collapse" | "outline" => {
            "no QML equivalent; Rectangle.border takes a width and a colour only"
        }
        _ => "no Qt lowering yet: nothing in this emitter reads this property",
    }
}

/// Find the first prop named `name` in a base/state prop list.
///
///
/// Almost every style read in this emitter funnels through here --
/// `style_prop_any` delegates to it rather than searching itself -- which is
/// what lets a single recording point see new lowering work automatically.
/// Value-sensitive lowerings use [`lowered_style_prop`] instead: a property
/// with an unsupported value must remain unread so the degradation reporter
/// does not mistake a rejected value for native coverage.
fn style_prop<'p>(props: &'p [StyleProp], name: &str) -> Option<&'p str> {
    record_style_read(props, name);
    props
        .iter()
        .find(|p| p.name == name)
        .map(|p| p.value.as_str())
}

/// Find and convert one property, recording support only when conversion
/// succeeds.
///
/// This is deliberately distinct from `style_prop(...).and_then(convert)`.
/// The latter records the lookup before learning that (for example) `100%`
/// cannot become a scalar QML length, which would erase a real degradation
/// even though the generated control still lacks that geometry.
fn lowered_style_prop(
    props: &[StyleProp],
    name: &str,
    convert: fn(&str) -> Option<String>,
) -> Option<String> {
    let raw = props
        .iter()
        .find(|prop| prop.name == name)
        .map(|prop| prop.value.as_str())?;
    let lowered = convert(raw)?;
    record_style_read(props, name);
    Some(lowered)
}

/// Recognise the one CSS overflow combination Qt can preserve on a draggable
/// text container. The three declarations are one semantic unit: consuming
/// only `overflow: hidden`, for example, would hide the fact that wrapping or
/// ellipsis was still lost. Record all three only after the complete trio is
/// known to be supported.
fn lowers_single_line_ellipsis(props: &[StyleProp]) -> bool {
    let value = |name: &str| {
        props
            .iter()
            .find(|prop| prop.name == name)
            .map(|prop| prop.value.trim().trim_matches('"'))
    };
    let supported = value("overflow") == Some("hidden")
        && value("text-overflow") == Some("ellipsis")
        && value("white-space") == Some("nowrap");
    if supported {
        for name in ["overflow", "text-overflow", "white-space"] {
            record_style_read(props, name);
        }
    }
    supported
}

/// One active style layer and the QML predicate that selects it.
struct StateLayer<'a> {
    cond_expr: String,
    props: &'a [StyleProp],
}

/// Collect UI49 slot-owned states first (in model slot order), followed by
/// explicit `state-when-*` layers in layout property order. Folding this list
/// from first to last makes structural and interaction states override enum
/// axes while preserving deterministic precedence between simultaneous axes.
fn collect_state_layers<'a>(
    node: &LayoutNode,
    part_name: &str,
    part_styles: &'a PartStyleMap,
) -> Vec<StateLayer<'a>> {
    let mut layers = Vec::new();
    if let Some(owned) = part_styles.slot_states.get(part_name) {
        for state in owned {
            if let Some(props) = part_styles.get(&state.state_key) {
                layers.push(StateLayer {
                    cond_expr: state.cond_expr.clone(),
                    props: props.as_slice(),
                });
            }
        }
    }

    for prop in &node.props {
        let Some(state_name) = prop.name.strip_prefix("state-when-") else {
            continue;
        };
        let Some(props) = part_styles.get(&format!("{part_name}:{state_name}")) else {
            continue;
        };
        let cond_expr = match &prop.value {
            LayoutPropValue::Expr(text) => text.clone(),
            LayoutPropValue::SlotRef(name) => {
                let ident = to_camel_case_first_lower(name);
                if !is_safe_identifier(&ident) {
                    continue;
                }
                ident
            }
            LayoutPropValue::Keyword(name) if is_safe_identifier(name) => name.clone(),
            _ => continue,
        };
        layers.push(StateLayer {
            cond_expr,
            props: props.as_slice(),
        });
    }
    layers
}

fn style_prop_any<'a>(props: &'a [StyleProp], names: &[&str]) -> Option<&'a str> {
    names.iter().find_map(|name| style_prop(props, name))
}

/// Resolve a colour through base plus ordered state layers into a QML nested
/// ternary. The final layer is outermost and therefore has highest precedence.
fn conditional_color_expr(
    base: Option<String>,
    layers: &[StateLayer<'_>],
    names: &[&str],
    default: &str,
) -> Option<String> {
    let overrides: Vec<(&str, String)> = layers
        .iter()
        .filter_map(|layer| {
            style_prop_any(layer.props, names)
                .and_then(qml_hex_color_or_none)
                .map(|value| (layer.cond_expr.as_str(), value))
        })
        .collect();
    if base.is_none() && overrides.is_empty() {
        return None;
    }

    let mut expr = format!("\"{}\"", base.as_deref().unwrap_or(default));
    for (condition, value) in overrides {
        expr = format!("( {condition} ) ? \"{value}\" : {expr}");
    }
    Some(expr)
}

/// A numeric property that a state layer may override, folded into the same
/// nested-ternary shape [`conditional_color_expr`] produces for colours.
///
/// Kept separate rather than generalising the colour builder: that one quotes
/// its output and validates hex, both of which would be wrong for a number.
fn conditional_number_expr(
    base: Option<String>,
    layers: &[StateLayer<'_>],
    name: &str,
    default: &str,
) -> Option<String> {
    conditional_scalar_expr(base, layers, name, default, qml_number_or_none)
}

/// The px-valued twin of [`conditional_number_expr`].
///
/// These must stay separate because the converter is what decides whether a
/// layer's override is seen at all. `qml_number_or_none` rejects any value
/// carrying a unit, so routing `border-width` or `border-radius` through it
/// silently skipped every `2px` override and produced a conditional
/// expression made only of the base -- a constant that compiles, renders, and
/// is wrong. That is a whole class of bug this emitter can express: reusing a
/// helper whose converter does not match the property's unit.
fn conditional_px_expr(
    base: Option<String>,
    layers: &[StateLayer<'_>],
    name: &str,
    default: &str,
) -> Option<String> {
    conditional_scalar_expr(base, layers, name, default, qml_px_or_none)
}

/// A px-valued conditional whose degradation accounting is value-sensitive.
///
/// Use this where accepting one spelling (a scalar or `px`) must not claim
/// support for other spellings of the same property (`100%`, `max-content`,
/// `calc(...)`).
fn conditional_lowered_px_expr(
    base_props: &[StyleProp],
    layers: &[StateLayer<'_>],
    name: &str,
    default: &str,
) -> Option<String> {
    let base = lowered_style_prop(base_props, name, qml_px_or_none);
    let overrides: Vec<(&str, String)> = layers
        .iter()
        .filter_map(|layer| {
            lowered_style_prop(layer.props, name, qml_px_or_none)
                .map(|value| (layer.cond_expr.as_str(), value))
        })
        .collect();
    if base.is_none() && overrides.is_empty() {
        return None;
    }

    let mut expr = base.unwrap_or_else(|| default.to_string());
    for (condition, value) in overrides {
        expr = format!("( {condition} ) ? {value} : {expr}");
    }
    Some(expr)
}

/// Preserve the CSS fill-width spelling on a Qt Quick control.
///
/// `width: 100%` is not a scalar width. A control inside `RowLayout` or
/// `ColumnLayout` expresses the same request with the attached
/// `Layout.fillWidth` property. The lowering is deliberately all-or-nothing
/// across state layers: a base fill width can remain a static `true` only when
/// every width override also asks to fill. A state that switches to `120px`,
/// `75%`, or an intrinsic keyword stays visible to the degradation reporter
/// rather than being flattened into the wrong geometry.
fn host_control_has_fill_width(base: &[StyleProp], layers: &[StateLayer<'_>]) -> bool {
    fn raw_width(props: &[StyleProp]) -> Option<&str> {
        props
            .iter()
            .find(|prop| prop.name == "width")
            .map(|prop| prop.value.trim().trim_matches('"').trim())
    }
    if raw_width(base) != Some("100%") {
        return false;
    }
    if layers
        .iter()
        .filter_map(|layer| raw_width(layer.props))
        .any(|width| width != "100%")
    {
        return false;
    }

    record_style_read(base, "width");
    for layer in layers {
        if raw_width(layer.props).is_some() {
            record_style_read(layer.props, "width");
        }
    }
    true
}

/// Shared body of the two scalar builders above. `convert` is the whole
/// difference between them.
fn conditional_scalar_expr(
    base: Option<String>,
    layers: &[StateLayer<'_>],
    name: &str,
    default: &str,
    convert: fn(&str) -> Option<String>,
) -> Option<String> {
    let overrides: Vec<(&str, String)> = layers
        .iter()
        .filter_map(|layer| {
            style_prop(layer.props, name)
                .and_then(convert)
                .map(|value| (layer.cond_expr.as_str(), value))
        })
        .collect();
    if base.is_none() && overrides.is_empty() {
        return None;
    }
    let mut expr = base.unwrap_or_else(|| default.to_string());
    for (condition, value) in overrides {
        expr = format!("( {condition} ) ? {value} : {expr}");
    }
    Some(expr)
}

/// A bare number (`0.4`, `1`) for a QML numeric property. Rejects anything
/// with a unit or shape this emitter cannot pass through verbatim, so a
/// percentage or `calc()` becomes no output rather than invalid QML.
fn qml_number_or_none(value: &str) -> Option<String> {
    let trimmed = value.trim().trim_matches('"');
    trimmed.parse::<f64>().ok().filter(|v| v.is_finite())?;
    Some(trimmed.to_string())
}

/// The lowered QML for a styled cell `Box`: the Rectangle's own property
/// lines plus the [`CellTextStyle`] to push down to the inner text.
struct StyledBox {
    /// Property lines to place inside the `Rectangle { ... }` (geometry,
    /// border, conditional background colour). Each already indented by
    /// the caller-supplied pad.
    rect_lines: Vec<String>,
    /// Text styling for the cell's value, threaded to descendant `Text` /
    /// `TextInput`.
    text_style: CellTextStyle,
}

/// Lower a styled cell `Box`'s base props plus ordered slot-owned and explicit
/// state blocks into [`StyledBox`].
///
/// `ctx` supplies the part-style map and the optional column-width
/// threading (`columnWidths[<enclosing-index>]`). The state predicates
/// Explicit predicates are read from `node`'s `state-when-*` props.
fn lower_styled_box(node: &LayoutNode, part: &str, ctx: &EmitCtx) -> StyledBox {
    let base: &[StyleProp] = ctx
        .part_styles
        .get(part)
        .map(|v| v.as_slice())
        .unwrap_or(&[]);
    let state_layers = collect_state_layers(node, part, ctx.part_styles);

    let mut rect_lines: Vec<String> = qml_rotation_lines(base, &state_layers);

    // --- Geometry -----------------------------------------------------
    // height → implicitHeight (+ Layout.preferredHeight for layout
    // children). width → implicitWidth. Column-width threading, when
    // available, overrides any part `width` via Layout.preferredWidth.
    if let Some(h) = style_prop(base, "height").and_then(qml_px_or_none) {
        rect_lines.push(format!("implicitHeight: {h}"));
        rect_lines.push(format!("Layout.preferredHeight: {h}"));
    }
    let threaded_width = match (&ctx.col_widths_slot, &ctx.enclosing_index) {
        (Some(slot), Some(idx)) => Some(format!("{slot}[{idx}]")),
        _ => None,
    };
    if let Some(w) = &threaded_width {
        rect_lines.push(format!("Layout.preferredWidth: {w}"));
        rect_lines.push(format!("implicitWidth: {w}"));
    } else if let Some(w) = style_prop(base, "width").and_then(qml_px_or_none) {
        rect_lines.push(format!("implicitWidth: {w}"));
        rect_lines.push(format!("Layout.preferredWidth: {w}"));
    }
    // A preferred width alone may shrink under RowLayout pressure. Preserve
    // fixed non-shrink intent; table threading and state geometry take priority.
    if threaded_width.is_none() && matches!(node.tag.as_str(), "Row" | "Column" | "Box") {
        if let Some(width) = static_delegate_min_width(base, &state_layers) {
            rect_lines.push(format!("Layout.minimumWidth: {width}"));
        }
    }
    if let Some(max_width) = style_prop(base, "max-width").and_then(qml_px_or_none) {
        rect_lines.push(format!("Layout.maximumWidth: {max_width}"));
    }
    if let Some(max_height) = style_prop(base, "max-height").and_then(qml_px_or_none) {
        rect_lines.push(format!("Layout.maximumHeight: {max_height}"));
    }
    if let Some(min_width) = style_prop(base, "min-width").and_then(qml_px_or_none) {
        rect_lines.push(format!("Layout.minimumWidth: {min_width}"));
    }
    if let Some(min_height) = style_prop(base, "min-height").and_then(qml_px_or_none) {
        rect_lines.push(format!("Layout.minimumHeight: {min_height}"));
    }

    // --- Border (conditional on state) --------------------------------
    // State-aware for the same reason `color` below is. Read from `base`
    // alone, a variant's border was the BASE variant's border: every Alert
    // and every Toast in the toolkit rendered `border.color: "#055160"`
    // whatever its `variant`, so a `danger` alert wore the `info` border
    // while its background correctly changed colour underneath it. The
    // background was conditional here and the border was not, which is the
    // drift this whole builder exists to prevent.
    let base_border_width = style_prop(base, "border-width").and_then(qml_px_or_none);
    if let Some(expr) = conditional_px_expr(base_border_width, &state_layers, "border-width", "0")
    {
        rect_lines.push(format!("border.width: {expr}"));
    }
    let base_border_color = style_prop(base, "border-color").and_then(qml_hex_color_or_none);
    if let Some(expr) =
        conditional_color_expr(base_border_color, &state_layers, &["border-color"], "transparent")
    {
        rect_lines.push(format!("border.color: {expr}"));
    }
    let base_radius = style_prop(base, "border-radius").and_then(qml_px_or_none);
    if let Some(expr) = conditional_px_expr(base_radius, &state_layers, "border-radius", "0") {
        rect_lines.push(format!("radius: {expr}"));
    }

    // --- Background (conditional on state) ----------------------------
    // Build a nested ternary in UI49 precedence order: explicit structural /
    // interaction states win over slot axes, and later slot axes win over
    // earlier axes. Only layers that set `background` participate.
    let base_bg = style_prop(base, "background")
        .or_else(|| style_prop(base, "background-color"))
        .and_then(qml_hex_color_or_none)
        // Cascade: a cell with no own background reads against the
        // table's `sheet` surface.
        .or_else(|| ctx.inherited.background.clone());
    if let Some(expr) = conditional_color_expr(
        base_bg,
        &state_layers,
        &["background", "background-color"],
        "transparent",
    ) {
        rect_lines.push(format!("color: {expr}"));
    }

    // `opacity` composites the box and its children, which is what a dimmed
    // `state disabled` part wants (#14708). Emitted here as well as in the two
    // `qml_rectangle_paint_lines*` builders because Qt assembles Rectangle
    // properties in three separate places -- a styled cell Box comes through
    // this one, and adding it to only the other two left it silently dropped
    // on exactly the parts most likely to declare it.
    let base_opacity = style_prop(base, "opacity").and_then(qml_number_or_none);
    if let Some(expr) = conditional_number_expr(base_opacity, &state_layers, "opacity", "1") {
        rect_lines.push(format!("opacity: {expr}"));
    }

    // --- Inner text styling -------------------------------------------
    // Font cascades from the table's `sheet` part when the cell omits it.
    let mut ts = CellTextStyle {
        fill_parent: true,
        horizontal_alignment: style_prop(base, "text-align").and_then(qml_text_align),
        font_family_mono: style_prop(base, "font-family")
            .map(|v| v.trim() == "monospace")
            .unwrap_or(ctx.inherited.font_family_mono),
        font_pixel_size: style_prop(base, "font-size")
            .and_then(qml_font_pixel_size)
            .or_else(|| ctx.inherited.font_pixel_size.clone()),
        font_bold: style_prop(base, "font-weight").and_then(qml_font_weight_is_bold),
        single_line_elide: false,
        font_binding: if style_prop(base, "font-size").is_some() { None } else { ctx.inherited.font_binding.clone() },
        padding: style_prop(base, "padding").and_then(qml_px_or_none),
        color: None,
    };
    // Base text colour cascades from `sheet` when the cell omits it.
    let base_fg = style_prop(base, "color")
        .and_then(qml_hex_color_or_none)
        .or_else(|| ctx.inherited.color.clone());
    ts.color = conditional_color_expr(base_fg, &state_layers, &["color"], "black");

    StyledBox {
        rect_lines,
        text_style: ts,
    }
}

// =====================================================================
// Content-sized styled boxes (UI21 §2.2, rule 6)
// =====================================================================
//
// A styled `Box [part]` lowers to a `Rectangle`. The lowering was written
// for table cells, which always know their size: a threaded column width,
// or an authored `width` / `height`. A region with no authored size, such as
// every Engram screen region, got neither, so it published `0 x 0`. The
// layout above it then gave it no room, and everything inside it was
// invisible to the `ScrollView` that should have scrolled it.
//
// So an open axis is measured from the box's direct children:
//
// ```text
//   Rectangle {                                         // the styled Box
//       implicitWidth:  mosaicBoxChild0.implicitWidth  + left + right
//       implicitHeight: mosaicBoxChild0.implicitHeight + top  + bottom
//       ColumnLayout { id: mosaicBoxChild0; x: left; y: top; … }
//   }
// ```
//
// The children's *implicit* sizes, never `childrenRect`: a cell's content
// anchors to the box (`anchors.fill: parent`), and `childrenRect` would read
// that content's geometry, which is the box's own size, back into the box's
// size. An implicit size never comes from the item's own geometry, so the
// chain cannot close into a loop.

/// A styled box's children, given the ids the box reads them by and the
/// inset its padding asks for.
struct MeasuredBoxChildren {
    /// The children's QML, with an `id:` (and `x:` / `y:`) added where
    /// needed.
    children_qml: String,
    /// One id per measured top-level child, in order.
    ids: Vec<String>,
}

/// Name each top-level child of a styled box and inset it by the padding.
///
/// `children_qml` is what the children walker emitted at `depth`. A
/// "top-level child" is an object opened while no other object is open,
/// tracked by brace depth rather than indentation: an elevation wrapper
/// writes its shadowed element at its own indentation, inside its braces
/// (see [`qml_elevation_wrap`]), and indentation alone would read that
/// element as a second sibling.
///
/// For each top-level object, looking only at its own property lines:
///
/// | object            | id                         | inset          |
/// |-------------------|----------------------------|----------------|
/// | `Repeater`        | none, not measured         | none           |
/// | carries `id:`     | that id                    | as below       |
/// | otherwise         | `mosaicBoxChild<N>`, added | as below       |
///
/// The inset is `x: left` / `y: top`, skipped for an edge of `0` and for an
/// object that anchors itself (any `anchors.*` line) or already places
/// itself on that axis. A `Repeater` has no implicit size, and the
/// delegates it creates are parented to the box itself, out of reach of any
/// id written here.
///
/// The editing is mechanical, on text this emitter wrote itself, one
/// property per line. That is safe for the same reason
/// [`inject_qml_child_line`] is.
fn measure_box_children(
    children_qml: &str,
    depth: usize,
    left: &str,
    top: &str,
    ctx: &EmitCtx,
) -> MeasuredBoxChildren {
    /// One top-level object: the index of its opening line, its element
    /// name and its own property names (with the `id:` value, if any).
    struct Block {
        opening: usize,
        element: String,
        properties: Vec<String>,
        id: Option<String>,
    }

    let lines: Vec<&str> = children_qml.split_inclusive('\n').collect();
    let mut blocks: Vec<Block> = Vec::new();
    let mut nesting = 0i32;
    for (index, line) in lines.iter().enumerate() {
        let text = line.trim_end_matches(['\n', '\r']);
        let delta = qml_brace_delta(text);
        if nesting == 0 && delta > 0 {
            let element = text.trim().trim_end_matches('{').trim().to_string();
            blocks.push(Block {
                opening: index,
                element,
                properties: Vec::new(),
                id: None,
            });
        } else if nesting == 1 {
            if let (Some(block), Some(name)) =
                (blocks.last_mut(), qml_top_level_property(text.trim_start()))
            {
                if name == "id" {
                    block.id = text
                        .split_once(':')
                        .map(|(_, value)| value.trim().to_string());
                }
                block.properties.push(name.to_string());
            }
        }
        nesting += delta;
    }

    let inner_pad = "    ".repeat(depth + 1);
    let mut inserts: HashMap<usize, Vec<String>> = HashMap::new();
    let mut ids = Vec::new();
    for block in blocks {
        if block.element == "Repeater" {
            continue;
        }
        let mut added = Vec::new();
        let id = match block.id {
            Some(id) => id,
            None => {
                let value = ctx.next_box_child_id.get();
                ctx.next_box_child_id.set(value + 1);
                let id = format!("mosaicBoxChild{value}");
                added.push(format!("id: {id}"));
                id
            }
        };
        ids.push(id);
        let anchored = block
            .properties
            .iter()
            .any(|name| name.starts_with("anchors."));
        let places = |axis: &str| block.properties.iter().any(|name| name == axis);
        if !anchored && left != "0" && !places("x") {
            added.push(format!("x: {left}"));
        }
        if !anchored && top != "0" && !places("y") {
            added.push(format!("y: {top}"));
        }
        if !added.is_empty() {
            inserts.insert(block.opening, added);
        }
    }

    let mut out = String::with_capacity(children_qml.len() + 64 * inserts.len());
    for (index, line) in lines.iter().enumerate() {
        out.push_str(line);
        for added in inserts.get(&index).into_iter().flatten() {
            out.push_str(&inner_pad);
            out.push_str(added);
            out.push('\n');
        }
    }
    MeasuredBoxChildren {
        children_qml: out,
        ids,
    }
}

/// The `implicitWidth` / `implicitHeight` lines a styled box needs on each
/// axis its own lowering left unsized (UI21 §2.2, rule 6).
///
/// `rect_lines` are the box's lines from [`lower_styled_box`]. An axis that
/// already has an `implicit*` line was sized by the author, or by a table's
/// column-width thread, and keeps it. `padding` is `[left, top, right,
/// bottom]`. With several children the size is their maximum, because the
/// children of a Qt `Box` share its origin:
///
/// ```text
///   one child    implicitWidth: a.implicitWidth + 8 + 8
///   two          implicitWidth: Math.max(a.implicitWidth, b.implicitWidth) + 8 + 8
/// ```
///
/// A box with no measurable child (no children, or only `For`s) gets
/// nothing, as before.
fn content_box_size_lines(
    rect_lines: &[String],
    ids: &[String],
    padding: [&str; 4],
) -> Vec<String> {
    let [left, top, right, bottom] = padding;
    if ids.is_empty() {
        return Vec::new();
    }
    let extent = |property: &str| {
        let terms: Vec<String> = ids.iter().map(|id| format!("{id}.{property}")).collect();
        match terms.as_slice() {
            [one] => one.clone(),
            many => format!("Math.max({})", many.join(", ")),
        }
    };
    let sized = |property: &str| {
        rect_lines
            .iter()
            .any(|line| line.starts_with(&format!("{property}:")))
    };
    let mut lines = Vec::new();
    if !sized("implicitWidth") {
        lines.push(format!(
            "implicitWidth: {} + {left} + {right}",
            extent("implicitWidth")
        ));
    }
    if !sized("implicitHeight") {
        lines.push(format!(
            "implicitHeight: {} + {top} + {bottom}",
            extent("implicitHeight")
        ));
    }
    lines
}

fn part_style_props<'a>(node: &LayoutNode, ctx: &'a EmitCtx<'_>) -> Option<&'a [StyleProp]> {
    let part = node.part_name.as_deref()?;
    ctx.part_styles.get(part).map(|props| props.as_slice())
}

fn qml_layout_size_lines_with_states(
    props: &[StyleProp],
    state_layers: &[StateLayer<'_>],
) -> Vec<String> {
    let mut lines = Vec::new();
    let width = conditional_px_expr(
        style_prop(props, "width").and_then(qml_px_or_none),
        state_layers,
        "width",
        "0",
    );
    if let Some(width) = width {
        lines.push(format!("implicitWidth: {width}"));
        lines.push(format!("Layout.preferredWidth: {width}"));
    }
    let height = conditional_px_expr(
        style_prop(props, "height").and_then(qml_px_or_none),
        state_layers,
        "height",
        "0",
    );
    if let Some(height) = height {
        lines.push(format!("implicitHeight: {height}"));
        lines.push(format!("Layout.preferredHeight: {height}"));
    }
    if let Some(max_width) = style_prop(props, "max-width").and_then(qml_px_or_none) {
        lines.push(format!("Layout.maximumWidth: {max_width}"));
    }
    if let Some(max_height) = style_prop(props, "max-height").and_then(qml_px_or_none) {
        lines.push(format!("Layout.maximumHeight: {max_height}"));
    }
    if let Some(min_width) = style_prop(props, "min-width").and_then(qml_px_or_none) {
        lines.push(format!("Layout.minimumWidth: {min_width}"));
    }
    if let Some(min_height) = style_prop(props, "min-height").and_then(qml_px_or_none) {
        lines.push(format!("Layout.minimumHeight: {min_height}"));
    }
    lines
}

fn qml_layout_size_lines(props: &[StyleProp]) -> Vec<String> {
    qml_layout_size_lines_with_states(props, &[])
}

fn qml_layout_container_lines_with_states(
    props: &[StyleProp],
    state_layers: &[StateLayer<'_>],
) -> Vec<String> {
    let mut lines = qml_layout_size_lines_with_states(props, state_layers);
    if let Some(width) = static_delegate_min_width(props, state_layers) {
        lines.push(format!("Layout.minimumWidth: {width}"));
    }
    if let Some(gap) = style_prop(props, "gap").and_then(qml_px_or_none) {
        lines.push(format!("spacing: {gap}"));
    }
    lines
}

fn qml_layout_container_lines(props: &[StyleProp]) -> Vec<String> {
    qml_layout_container_lines_with_states(props, &[])
}

fn qml_child_alignment_line(props: &[StyleProp], container_tag: &str) -> Option<String> {
    let value = props
        .iter()
        .find(|prop| prop.name == "align")?
        .value
        .trim();
    let alignment = match (container_tag, value) {
        ("Row", "center-vertical" | "center") => "Qt.AlignVCenter",
        ("Column", "center-horizontal" | "center") => "Qt.AlignHCenter",
        _ => return None,
    };
    record_style_read(props, "align");
    Some(format!("Layout.alignment: {alignment}"))
}

/// The two `elevation` tiers (UI41, issue #12028 item 1), mapped to a
/// QtQuick.Effects `MultiEffect` drop shadow. Qt 6.5+'s `MultiEffect` is the
/// modern, non-deprecated shadow primitive (the older
/// `Qt5Compat.GraphicalEffects DropShadow` needs an extra compatibility
/// module) — it has no CSS-shaped blur/spread/color/opacity value either,
/// just `shadowBlur`/`shadowColor`/`shadowVerticalOffset`, so each tier is a
/// fixed set of constants, not a reproduction of any authored `box-shadow`
/// value. The vertical offsets (4 / 16) match `mosaic-emit-xaml`'s
/// `ElevationTier::translation_z` and `mosaic-emit-compose`'s `dp()` so a
/// `raised`/`overlay` part reads the same "how far off the surface" intent
/// on every backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ElevationTier {
    /// A static "raised card" — cards, selected rows/tabs, static panels.
    /// Every real `elevation` usage in this repo today is `Raised`.
    Raised,
    /// An element floating above everything else — modals, popovers,
    /// tooltips, dropdowns, toasts. No real caller yet, wired up now so a
    /// future overlay component doesn't need its own emitter change.
    Overlay,
}

impl ElevationTier {
    /// `(shadowColor, shadowBlur, shadowVerticalOffset)` — verified against
    /// a real Qt 6.8.1 `qml` runtime via `Item.grabToImage`: these exact
    /// values render a visible soft shadow under a white card (see this
    /// PR's CHANGELOG for the screenshot narrative — an earlier probe with
    /// a near-white probe background made the same values LOOK invisible,
    /// which briefly looked like a rendering bug but was a probe-contrast
    /// artifact, not an emitter defect).
    fn shadow_params(self) -> (&'static str, &'static str, &'static str) {
        match self {
            ElevationTier::Raised => ("#40000000", "0.5", "4"),
            ElevationTier::Overlay => ("#60000000", "0.8", "16"),
        }
    }
}

/// Read a part's `elevation` prop (UI41, issue #12028 item 1) — the signal
/// that this element wants a native `MultiEffect` drop shadow. mosstyle's
/// `validate()` already restricts `elevation` to exactly `raised`/`overlay`
/// before this emitter ever sees it (any other value is a hard compile
/// error), so an unrecognized value here is treated defensively as "no
/// elevation" rather than panicking. Base props only — matches
/// `mosaic-emit-xaml`/`mosaic-emit-compose`'s `part_elevation_tier`; no real
/// part conditions elevation on a state today. A non-inset CSS `box-shadow`
/// authored beside a supported elevation token is the web fallback for the
/// same depth intent, so the native shadow consumes that companion too.
fn part_elevation_tier(base_props: &[StyleProp]) -> Option<ElevationTier> {
    let value = base_props
        .iter()
        .find(|p| p.name == "elevation")?
        .value
        .as_str();
    let tier = match value {
        "raised" => Some(ElevationTier::Raised),
        "overlay" => Some(ElevationTier::Overlay),
        _ => None,
    };
    if tier.is_some() {
        // #17126 -- this helper participates in real lowering without going
        // through `style_prop`, so it must make the successful read explicit.
        // Recording only recognised tiers keeps a manually constructed or
        // future unsupported value visible to the drop reporter.
        record_style_read(base_props, "elevation");

        // #17386 -- TaskApp authors the web-facing CSS shadow and portable
        // elevation token together. Qt already emits equivalent native depth
        // from the supported token, so the non-inset companion is not a real
        // drop. Inset shadows are drawing effects and remain explicit debt.
        if base_props
            .iter()
            .find(|prop| prop.name == "box-shadow")
            .is_some_and(|prop| !prop.value.to_ascii_lowercase().contains("inset"))
        {
            record_style_read(base_props, "box-shadow");
        }
    }
    tier
}

/// Allocate the next `mosaicElevation<N>` id — the unique `id:` a
/// `MultiEffect`'s `source`/`anchors.fill` need to reference back to the
/// element they shadow.
/// UI79 -- a unique id for the content layout inside a styled wrapper
/// that also draws edge strips. Mirrors [`next_elevation_id`]; reuses its
/// counter so the two id spaces cannot collide.
fn next_content_id(ctx: &EmitCtx<'_>) -> String {
    let value = ctx.next_elevation_id.get();
    ctx.next_elevation_id.set(value + 1);
    format!("mosaicContent{value}")
}

fn next_elevation_id(ctx: &EmitCtx<'_>) -> String {
    let value = ctx.next_elevation_id.get();
    ctx.next_elevation_id.set(value + 1);
    format!("mosaicElevation{value}")
}

/// Wrap `element_qml` — a fully-rendered element that already carries `id:
/// {source_id}` (allocated by [`next_elevation_id`], or reused from an
/// element like `HostDraggable`'s drag-source `Item` that already has one)
/// — plus a `MultiEffect` shadow sibling inside ONE outer `Item`, or return
/// `element_qml` unchanged when `elevation` is `None`.
///
/// Unlike XAML's `Translation`/`.Shadow` (attributes/property-elements on
/// the SAME object) or Compose's `Modifier.shadow(...)` (one link in the
/// SAME modifier chain), QtQuick's `MultiEffect` is a full, independent
/// item. A naive "emit it as a plain sibling right after the element it
/// shadows" shape (this function's first implementation) has two real bugs,
/// both found only by actually launching the real generated TaskApp/
/// ProjectNav packages with `qml`/`qmlscene` — `qmllint`'s static pass
/// catches neither:
///
/// 1. Every `If`/`Else` branch lowers to a `Loader { sourceComponent:
///    Component { <branch body> } }` (see `emit_if_qml`/`emit_branch_body`).
///    `Component` accepts exactly ONE top-level child. A shadowed element
///    that happens to be the sole child of a conditional branch — e.g. real
///    `notes-row-on`/`project-on` toggle buttons — put TWO top-level
///    siblings (the element + its `MultiEffect`) inside that one
///    `Component`, which fails to LOAD (not merely lint) with "Invalid
///    component body specification". Wrapping both in an `Item` makes the
///    `Item` the sole Component root, fixing this unconditionally.
/// 2. A `MultiEffect` that is a DIRECT child of a `RowLayout`/`ColumnLayout`
///    triggers `qmllint`'s `Quick.layout-positioning` "undefined behavior"
///    warning for its `anchors.fill`. Empirically (a real `grabToImage`
///    screenshot) this still renders correctly on the pinned Qt 6.8.1, but
///    avoiding a documented-undefined pattern outright beats relying on one
///    version's observed behavior. The wrapping `Item` is never itself
///    Layout-managed unless placed as a Layout child (which the wrapper's
///    own `Layout.preferred*` lines below handle), so the inner element and
///    its `MultiEffect` anchor to a plain `Item`, not to the ambient
///    layout — fixing this too, as a side effect of the same wrapper.
///
/// The wrapper's `implicitWidth`/`implicitHeight`/`Layout.preferred*` all
/// mirror `source_id`'s own already-computed implicit size via a live
/// binding, so nothing about how each call site computes its own sizing
/// needs to change or be duplicated; the extra `Layout.*` lines are inert
/// (and harmless) when the wrapper isn't actually a `RowLayout`/
/// `ColumnLayout` child.
fn qml_elevation_wrap(
    element_qml: String,
    elevation: Option<ElevationTier>,
    source_id: &str,
    pad: &str,
) -> String {
    let Some(tier) = elevation else {
        return element_qml;
    };
    let (color, blur, voffset) = tier.shadow_params();
    let inner_pad = format!("{pad}    ");
    format!(
        "{pad}Item {{\n\
         {inner_pad}implicitWidth: {source_id}.implicitWidth\n\
         {inner_pad}implicitHeight: {source_id}.implicitHeight\n\
         {inner_pad}Layout.preferredWidth: {source_id}.implicitWidth\n\
         {inner_pad}Layout.preferredHeight: {source_id}.implicitHeight\n\
         {element_qml}\
         {inner_pad}MultiEffect {{\n\
         {inner_pad}    source: {source_id}\n\
         {inner_pad}    anchors.fill: {source_id}\n\
         {inner_pad}    shadowEnabled: true\n\
         {inner_pad}    shadowColor: \"{color}\"\n\
         {inner_pad}    shadowBlur: {blur}\n\
         {inner_pad}    shadowVerticalOffset: {voffset}\n\
         {inner_pad}}}\n\
         {pad}}}\n"
    )
}

/// Item rotation is visual only: Qt Quick layouts continue using the original
/// width and height. Canonicalize a finite number instead of interpolating
/// authored syntax into executable QML; chains and other units remain debt.
fn qml_rotation_degrees(value: &str) -> Option<String> {
    let angle = value.trim().trim_matches('"').trim()
        .strip_prefix("rotate(")?.strip_suffix("deg)")?.trim()
        .parse::<f64>().ok()?;
    angle.is_finite().then(|| angle.to_string())
}

/// Last active state wins, matching the other conditional paint properties.
/// Record only accepted conversions so a rejected override stays observable.
fn qml_rotation_lines(base: &[StyleProp], layers: &[StateLayer<'_>]) -> Vec<String> {
    let mut rotation = lowered_style_prop(base, "transform", qml_rotation_degrees);
    for layer in layers {
        if let Some(angle) = lowered_style_prop(layer.props, "transform", qml_rotation_degrees) {
            rotation = Some(format!("( {} ) ? {angle} : {}", layer.cond_expr,
                rotation.as_deref().unwrap_or("0")));
        }
    }
    rotation.map(|angle| vec!["transformOrigin: Item.Center".into(), format!("rotation: {angle}")])
        .unwrap_or_default()
}

fn qml_rectangle_paint_lines(props: &[StyleProp]) -> Vec<String> {
    let mut lines = Vec::new();
    lines.extend(qml_rotation_lines(props, &[]));
    if let Some(background) = style_prop(props, "background")
        .or_else(|| style_prop(props, "background-color"))
        .and_then(qml_hex_color_or_none)
    {
        lines.push(format!("color: \"{background}\""));
    }
    if let Some(radius) = style_prop(props, "border-radius").and_then(qml_px_or_none) {
        lines.push(format!("radius: {radius}"));
    }
    if let Some(border_color) = style_prop(props, "border-color").and_then(qml_hex_color_or_none) {
        lines.push(format!("border.color: \"{border_color}\""));
    }
    if let Some(border_width) = style_prop(props, "border-width").and_then(qml_px_or_none) {
        lines.push(format!("border.width: {border_width}"));
    }
    if let Some(opacity) = style_prop(props, "opacity").and_then(qml_number_or_none) {
        lines.push(format!("opacity: {opacity}"));
    }
    lines
}

/// Rectangle paint with UI49 slot states and explicit `state-when-*` layers.
/// Both generic layout containers and specialized controls use the same
/// conditional-colour builder so their precedence cannot drift.
fn qml_rectangle_paint_lines_with_states(
    base: &[StyleProp],
    layers: &[StateLayer<'_>],
) -> Vec<String> {
    let mut lines = Vec::new();
    lines.extend(qml_rotation_lines(base, layers));
    let base_background =
        style_prop_any(base, &["background", "background-color"]).and_then(qml_hex_color_or_none);
    if let Some(background) = conditional_color_expr(
        base_background,
        layers,
        &["background", "background-color"],
        "transparent",
    ) {
        lines.push(format!("color: {background}"));
    }

    let base_radius = style_prop(base, "border-radius").and_then(qml_px_or_none);
    if let Some(radius) = conditional_px_expr(base_radius, layers, "border-radius", "0") {
        lines.push(format!("radius: {radius}"));
    }
    let base_border = style_prop(base, "border-color").and_then(qml_hex_color_or_none);
    if let Some(border) =
        conditional_color_expr(base_border, layers, &["border-color"], "transparent")
    {
        lines.push(format!("border.color: {border}"));
    }
    // Conditional for the same reason the colour above is: a state that
    // thickens or removes a border is as ordinary as one that recolours it,
    // and a base-only width silently pinned every state to the base's.
    let base_border_width = style_prop(base, "border-width").and_then(qml_px_or_none);
    if let Some(border_width) =
        conditional_px_expr(base_border_width, layers, "border-width", "0")
    {
        lines.push(format!("border.width: {border_width}"));
    }
    // `opacity` is an Item property, so it composites the element AND its
    // children -- which is the semantics a dimmed `state disabled` part wants
    // (#14708). State-aware because that is the case it exists for: a base-only
    // opacity would leave UI57's `state disabled { opacity: … }` unlowered.
    let base_opacity = style_prop(base, "opacity").and_then(qml_number_or_none);
    if let Some(opacity) = conditional_number_expr(base_opacity, layers, "opacity", "1") {
        lines.push(format!("opacity: {opacity}"));
    }
    lines
}

/// UI39 `Path`'s `.msl` paint properties for `line`/`curve`'s `ShapePath` —
/// `fillColor`/`strokeColor`/`strokeWidth`, mapped from the same
/// `background`/`border-color`/`border-width` every other primitive already
/// authors (UI39 §3.2's zero-new-style-properties design). `circle` reuses
/// [`qml_rectangle_paint_lines`] directly instead — `Rectangle`'s own
/// `color`/`border.color`/`border.width` properties already match
/// `background`/`border-color`/`border-width` 1:1, unlike `ShapePath`, whose
/// property names differ.
///
/// `fillColor` always gets an explicit line (defaulting to `"transparent"`)
/// rather than being omitted when unset: `ShapePath`'s own default fill is
/// solid black, which would silently paint a filled wedge behind an
/// author's stroke-only line or curve.
fn qml_shape_path_paint_lines(props: &[StyleProp]) -> Vec<String> {
    let mut lines = Vec::new();
    let fill = style_prop(props, "background")
        .or_else(|| style_prop(props, "background-color"))
        .and_then(qml_hex_color_or_none);
    lines.push(format!(
        "fillColor: \"{}\"",
        fill.unwrap_or_else(|| "transparent".to_string())
    ));
    if let Some(stroke) = style_prop(props, "border-color").and_then(qml_hex_color_or_none) {
        lines.push(format!("strokeColor: \"{stroke}\""));
    }
    if let Some(stroke_width) = style_prop(props, "border-width").and_then(qml_px_or_none) {
        lines.push(format!("strokeWidth: {stroke_width}"));
    }
    lines
}

/// A `Shape`'s `width`/`height` lines, sized to bound the given coordinates.
/// `ShapePath` coordinates are relative to the `Shape` element's own origin
/// (fixed at `(0, 0)` — `Path`'s coordinate props are already the local
/// values every current use case authors, so no offset is needed), and
/// QtQuick's `Shape` does not clip painted content to its declared bounds by
/// default — this size is an implicit-sizing hint for the parent layout,
/// not a correctness requirement for the painted geometry itself.
fn qml_shape_bounding_box_lines(xs: &[f64], ys: &[f64]) -> Vec<String> {
    let width = xs.iter().copied().fold(0.0_f64, f64::max);
    let height = ys.iter().copied().fold(0.0_f64, f64::max);
    vec![format!("width: {width}"), format!("height: {height}")]
}

/// The QML bounding-box lines for coordinates that may be bound.
///
/// With every coordinate literal this is exactly
/// [`qml_shape_bounding_box_lines`], so literal geometry lowers
/// byte-identically to before bindings existed. With any coordinate bound
/// the size becomes a QML binding, `Math.max(0, …)`, which re-evaluates as
/// the bound values change. The `0` floor matches the literal helper's
/// fold from `0.0`.
fn qml_path_bounding_box_lines(xs: &[PathCoord], ys: &[PathCoord]) -> Vec<String> {
    if let (Some(xs), Some(ys)) = (PathCoord::all_literal(xs), PathCoord::all_literal(ys)) {
        return qml_shape_bounding_box_lines(&xs, &ys);
    }
    let extent = |coords: &[PathCoord]| {
        let parts: Vec<String> = coords.iter().map(PathCoord::qml).collect();
        format!("Math.max(0, {})", parts.join(", "))
    };
    vec![format!("width: {}", extent(xs)), format!("height: {}", extent(ys))]
}

/// One `Path` geometry coordinate: a literal number, or a QML expression
/// for a bound one.
///
/// Bound coordinates are how a `For` draws data — SpiceWorkbench's waveform
/// is `For ( each: slot: waveform-segments , as: segment ) { Path (kind:
/// line, x1: ( segment[0] ), …) }` — so a literal-only `Path` cannot render
/// any plot (#16926). QML property bindings are JavaScript expressions that
/// re-evaluate when their inputs change, so a bound coordinate is simply
/// written where the literal would go:
///
/// | Authored            | QML                          |
/// |---------------------|------------------------------|
/// | `x1: 28`            | `28`                         |
/// | `x1: slot: start-x` | `Number(mosaicRoot.startX)`† |
/// | `x1: ( seg[0] )`    | `Number(seg[0])`†            |
///
/// † inside the finite guard described below.
///
/// `Number(…)` coerces whatever the slot or list element holds to a JS
/// number, the same coercion the Web Components lowering applies. A value
/// that is not finite (a diverged simulation's `NaN` or `Infinity`) becomes
/// `0`, the posture UI36 takes for live numbers, rather than a `NaN` size
/// that silently hides the shape. The guard is written inline as
/// `(isFinite(Number(e)) ? Number(e) : 0)`; re-evaluating `e` is safe because
/// the moslayout expression grammar has no calls or assignments.
#[derive(Debug, Clone)]
enum PathCoord {
    Literal(f64),
    Bound(String),
}

impl PathCoord {
    /// The value as QML source.
    fn qml(&self) -> String {
        match self {
            PathCoord::Literal(n) => n.to_string(),
            PathCoord::Bound(expr) => expr.clone(),
        }
    }

    /// Every coordinate's literal value, or `None` if any is bound.
    fn all_literal(coords: &[PathCoord]) -> Option<Vec<f64>> {
        coords
            .iter()
            .map(|c| match c {
                PathCoord::Literal(n) => Some(*n),
                PathCoord::Bound(_) => None,
            })
            .collect()
    }
}

/// `Number(e)` as a QML expression, with a non-finite result replaced by `0`.
fn qml_finite_number(expression: &str) -> String {
    format!("(isFinite(Number({expression})) ? Number({expression}) : 0)")
}

/// A circle's radius: like [`required_path_coord`], but a bound radius is
/// also floored at `0`, since a negative diameter is not a shape.
fn required_path_radius(node: &LayoutNode) -> Result<PathCoord, PipelineEmitError> {
    Ok(match required_path_coord(node, "r")? {
        PathCoord::Bound(expr) => PathCoord::Bound(format!("Math.max(0, {expr})")),
        literal => literal,
    })
}

/// Read a required `Path` geometry prop, e.g. `cx`/`cy`/`r`/`x1`, as a
/// literal or a binding (see [`PathCoord`]). A missing prop is still a clear
/// compile error, never a silent `0`.
fn required_path_coord(node: &LayoutNode, prop_name: &str) -> Result<PathCoord, PipelineEmitError> {
    match node.props.iter().find(|p| p.name == prop_name).map(|p| &p.value) {
        Some(LayoutPropValue::Number(n)) => Ok(PathCoord::Literal(*n)),
        Some(LayoutPropValue::SlotRef(slot)) => {
            let field = to_camel_case_first_lower(slot);
            validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            Ok(PathCoord::Bound(qml_finite_number(&format!("mosaicRoot.{field}"))))
        }
        Some(LayoutPropValue::Expr(expression)) if !expression.trim().is_empty() => {
            Ok(PathCoord::Bound(qml_finite_number(expression.trim())))
        }
        _ => Err(PipelineEmitError::UnknownPrimitive(format!(
            "Path missing required numeric prop '{prop_name}:'"
        ))),
    }
}

/// `Path [name] (kind: circle|line|curve, ...)` → real QML vector geometry.
/// UI39 §3.1's four shape kinds; `arc` is a stretch goal not implemented in
/// this PR (falls through to a named "not yet supported" error below, same
/// posture `Icon`'s glyph lowering has for unrecognized semantic names on
/// the XAML backend).
///
/// `circle` lowers to a plain `Rectangle` with `radius: width / 2` — QML has
/// no dedicated ellipse primitive, but a square `Rectangle` with a
/// half-width corner radius is the idiomatic circle, and its native
/// `color`/`border.color`/`border.width` properties already match
/// `background`/`border-color`/`border-width` with no remapping needed
/// (unlike XAML's `Ellipse`, which has no `Background`/`BorderBrush`
/// dependency properties at all). `line`/`curve` need `QtQuick.Shapes`
/// (`Shape` + `ShapePath` + `PathLine`/`PathQuad`), which has no equivalent
/// of `Rectangle`'s reusable paint properties, hence
/// [`qml_shape_path_paint_lines`]'s separate remap.
///
/// Verified empirically via `qmllint` and a real `qmlscene` launch before
/// writing this function — the exact syntax below (including the
/// `Stack`-child positioning fix in `emit_qml_children`, since QML's `Item`/
/// `Rectangle` support direct `x`/`y` properties rather than XAML's
/// `Margin`-based positioning) renders the crescent-moon worked example
/// from UI39 §3 correctly.
fn emit_path_qml(node: &LayoutNode, depth: usize, ctx: &EmitCtx) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let props: &[StyleProp] = node
        .part_name
        .as_deref()
        .and_then(|p| ctx.part_styles.get(p))
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let kind = find_keyword_prop(node, "kind").ok_or_else(|| {
        PipelineEmitError::UnknownPrimitive("Path missing required prop 'kind:'".to_string())
    })?;

    match kind {
        "circle" => {
            let cx = required_path_coord(node, "cx")?;
            let cy = required_path_coord(node, "cy")?;
            let r = required_path_radius(node)?;
            // All-literal geometry keeps its computed numbers; any binding
            // turns the same arithmetic into a QML binding expression.
            let (x, y, d) = match PathCoord::all_literal(&[cx.clone(), cy.clone(), r.clone()]) {
                Some(v) => {
                    let (cx, cy, r) = (v[0], v[1], v[2]);
                    ((cx - r).to_string(), (cy - r).to_string(), (2.0 * r).to_string())
                }
                None => (
                    format!("{} - {}", cx.qml(), r.qml()),
                    format!("{} - {}", cy.qml(), r.qml()),
                    match &r {
                        PathCoord::Literal(r) => (2.0 * r).to_string(),
                        PathCoord::Bound(_) => format!("2 * {}", r.qml()),
                    },
                ),
            };
            let mut out = String::new();
            writeln!(out, "{pad}Rectangle {{").unwrap();
            writeln!(out, "{pad}    x: {x}").unwrap();
            writeln!(out, "{pad}    y: {y}").unwrap();
            writeln!(out, "{pad}    width: {d}").unwrap();
            writeln!(out, "{pad}    height: {d}").unwrap();
            writeln!(out, "{pad}    radius: width / 2").unwrap();
            for line in qml_rectangle_paint_lines(props) {
                writeln!(out, "{pad}    {line}").unwrap();
            }
            writeln!(out, "{pad}}}").unwrap();
            Ok(out)
        }
        "line" => {
            let x1 = required_path_coord(node, "x1")?;
            let y1 = required_path_coord(node, "y1")?;
            let x2 = required_path_coord(node, "x2")?;
            let y2 = required_path_coord(node, "y2")?;
            let mut out = String::new();
            writeln!(out, "{pad}Shape {{").unwrap();
            for line in qml_path_bounding_box_lines(&[x1.clone(), x2.clone()], &[y1.clone(), y2.clone()]) {
                writeln!(out, "{pad}    {line}").unwrap();
            }
            writeln!(out, "{pad}    ShapePath {{").unwrap();
            for line in qml_shape_path_paint_lines(props) {
                writeln!(out, "{pad}        {line}").unwrap();
            }
            writeln!(out, "{pad}        startX: {}", x1.qml()).unwrap();
            writeln!(out, "{pad}        startY: {}", y1.qml()).unwrap();
            writeln!(out, "{pad}        PathLine {{ x: {}; y: {} }}", x2.qml(), y2.qml()).unwrap();
            writeln!(out, "{pad}    }}").unwrap();
            writeln!(out, "{pad}}}").unwrap();
            Ok(out)
        }
        "curve" => {
            let x1 = required_path_coord(node, "x1")?;
            let y1 = required_path_coord(node, "y1")?;
            let cx = required_path_coord(node, "cx")?;
            let cy = required_path_coord(node, "cy")?;
            let x2 = required_path_coord(node, "x2")?;
            let y2 = required_path_coord(node, "y2")?;
            let mut out = String::new();
            writeln!(out, "{pad}Shape {{").unwrap();
            for line in qml_path_bounding_box_lines(
                &[x1.clone(), cx.clone(), x2.clone()],
                &[y1.clone(), cy.clone(), y2.clone()],
            ) {
                writeln!(out, "{pad}    {line}").unwrap();
            }
            writeln!(out, "{pad}    ShapePath {{").unwrap();
            for line in qml_shape_path_paint_lines(props) {
                writeln!(out, "{pad}        {line}").unwrap();
            }
            writeln!(out, "{pad}        startX: {}", x1.qml()).unwrap();
            writeln!(out, "{pad}        startY: {}", y1.qml()).unwrap();
            writeln!(
                out,
                "{pad}        PathQuad {{ x: {}; y: {}; controlX: {}; controlY: {} }}",
                x2.qml(),
                y2.qml(),
                cx.qml(),
                cy.qml()
            )
            .unwrap();
            writeln!(out, "{pad}    }}").unwrap();
            writeln!(out, "{pad}}}").unwrap();
            Ok(out)
        }
        "arc" => Err(PipelineEmitError::UnknownPrimitive(
            "Path kind 'arc' is not yet supported by the Qt/QML emitter (deferred per spec PR sequence)"
                .to_string(),
        )),
        other => Err(PipelineEmitError::UnknownPrimitive(format!(
            "Path kind '{other}' is not a recognized shape kind (expected circle, line, curve, or arc)"
        ))),
    }
}

/// One padding length, PARSED and re-serialised rather than passed through.
///
/// `qml_px_or_none` is a CHARSET filter, not a numeric parse: it admits any
/// arrangement of `[0-9.-]`, so `-`, `1.2.3`, `1..2` and `5-` all survive it.
/// Interpolated raw those emit `x: -` (the generated QML does not parse at
/// all) or `implicitWidth: .. + 1-2` (it parses, and the trailing `-2` binds
/// to the whole sum -- silently wrong geometry).
///
/// Raised in review of #15247, because that change routes `padding-left` and
/// `padding-right` into generated source for the first time. The idiom is
/// already in this file -- `qml_font_pixel_size` parses and re-formats, with
/// a comment naming this exact failure -- so this follows it.
///
/// A NEGATIVE inset is declined rather than clamped. CSS has no negative
/// padding, and the emitter's job is to decline what it cannot express, not
/// to invent a value the author did not write.
///
/// The wider exposure is not fixed here: ~35 other call sites take
/// `qml_px_or_none` raw. Filed separately rather than widened blind.
fn qml_padding_px(value: &str) -> Option<String> {
    let parsed = qml_px_or_none(value)?.parse::<f64>().ok()?;
    if !parsed.is_finite() || parsed < 0.0 || parsed > f64::from(i32::MAX) {
        return None;
    }
    Some(format!("{parsed}"))
}

/// A part's padding resolved PER EDGE, as CSS resolves it: a longhand wins
/// over the shorthand, edge by edge, and an edge nobody mentions is zero.
///
/// Returned as `(left, top, right, bottom)`.
///
/// `qml_padding` reads ONE value -- `padding`, else `padding-top`, else
/// `padding-bottom` -- and that single value was fanned to all four edges.
/// `padding-left` and `padding-right` were never read at all, and the
/// `or_else` chain meant a longhand was skipped entirely whenever the
/// shorthand was also present. Trestle's emitted QML had 42 padding groups of
/// four and all 42 were internally uniform, against 19+ parts authoring four
/// different edges -- `task-detail` is `15 / 16 / 16 / 47` and rendered 15 on
/// every side (#15247).
fn qml_padding_edges(props: &[StyleProp]) -> (String, String, String, String) {
    let edge = |name: &str| qml_padding_edge(props, name).unwrap_or_else(|| "0".to_string());
    (
        edge("padding-left"),
        edge("padding-top"),
        edge("padding-right"),
        edge("padding-bottom"),
    )
}

fn qml_padding_edge(props: &[StyleProp], name: &str) -> Option<String> {
    style_prop(props, name)
        .and_then(qml_padding_px)
        .or_else(|| style_prop(props, "padding").and_then(qml_padding_px))
}

fn conditional_padding_edge_expr(
    base: &[StyleProp],
    state_layers: &[StateLayer<'_>],
    name: &str,
) -> Option<String> {
    let base_value = qml_padding_edge(base, name);
    let overrides: Vec<(&str, String)> = state_layers
        .iter()
        .filter_map(|layer| {
            qml_padding_edge(layer.props, name).map(|value| (layer.cond_expr.as_str(), value))
        })
        .collect();
    if base_value.is_none() && overrides.is_empty() {
        return None;
    }
    let mut expr = base_value.unwrap_or_else(|| "0".to_string());
    for (condition, value) in overrides {
        expr = format!("( {condition} ) ? {value} : {expr}");
    }
    Some(expr)
}

/// Does this part declare any padding at all, by shorthand or longhand?
///
/// Asked by `needs_container_wrapper`: a part whose ONLY padding is a
/// longhand still needs the wrapper, or the inset reaches nothing.
fn has_any_padding(props: &[StyleProp]) -> bool {
    ["padding", "padding-left", "padding-top", "padding-right", "padding-bottom"]
        .iter()
        .any(|name| style_prop(props, name).and_then(qml_padding_px).is_some())
}

/// UI79 -- splits `border-<edge>-<width|color>` into an edge index and
/// which half it sets. `None` for anything else, including `-style` (only
/// `solid` is drawn) and `border-top-left-radius`, which is a CORNER: it
/// splits into `top-left` + `radius` and fails the edge match.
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

/// UI79 -- does this part author any per-edge border WIDTH?
///
/// A colour alone draws nothing, so the width is what decides.
fn has_per_edge_border(props: &[StyleProp]) -> bool {
    props.iter().any(|p| {
        per_edge_border(&p.name)
            .map(|(_, which)| which == "width")
            .unwrap_or(false)
            && qml_px_or_none(&p.value).is_some()
    })
}

fn lowered_solid_per_edge_style(props: &[StyleProp], edge: &str, width: &str) -> bool {
    width.parse::<f64>().is_ok_and(|width| width > 0.0)
        && props
            .iter()
            .rev()
            .find(|p| p.name == format!("border-{edge}-style"))
            .is_some_and(|p| p.value.trim() == "solid")
}

/// An explicit `none` is a real native result too: the edge must not be
/// painted. Keep this value-sensitive so unsupported styles such as `dashed`
/// remain visible to the degradation reporter instead of being mistaken for
/// coverage.
fn lowered_hidden_per_edge_style(props: &[StyleProp], edge: &str, width: &str) -> bool {
    width.parse::<f64>().is_ok_and(|width| width > 0.0)
        && props
            .iter()
            .rev()
            .find(|p| p.name == format!("border-{edge}-style"))
            .is_some_and(|p| p.value.trim() == "none")
}

/// UI79 -- the child `Rectangle`s that draw a part's authored edges.
///
/// QML's `Rectangle.border` is all-four-edges, exactly like Compose's
/// `Modifier.border` and SwiftUI's `.border`, so each edge is DRAWN. On
/// Qt that means a child element rather than a property: a `Rectangle`
/// stretched along the edge by two opposing anchors and given a fixed
/// extent on the third.
///
/// The strips anchor to `parent`, which is the styled wrapper, so they
/// sit on the border box -- outside the inner layout's `x`/`y` inset,
/// where CSS puts them. They are siblings of that layout rather than
/// children of it, so they take no part in its spacing: a border must
/// not move anything.
fn qml_per_edge_border_lines(props: &[StyleProp], pad: &str) -> Vec<String> {
    let fallback_c = style_prop(props, "border-color").and_then(qml_hex_color_or_none);
    let mut out = Vec::new();
    for (idx, edge) in ["top", "right", "bottom", "left"].iter().enumerate() {
        let width_name = format!("border-{edge}-width");
        let Some(w) = props
            .iter()
            .find(|p| per_edge_border(&p.name) == Some((idx, "width")))
            .and_then(|p| qml_px_or_none(&p.value))
        else {
            continue;
        };
        // A negative extent is not a border; QML would silently paint
        // nothing, which is worse than refusing it here.
        if w.starts_with('-') {
            continue;
        }
        record_style_read(props, &width_name);
        if lowered_solid_per_edge_style(props, edge, &w) {
            let style_name = format!("border-{edge}-style");
            record_style_read(props, &style_name);
        }
        if lowered_hidden_per_edge_style(props, edge, &w) {
            let style_name = format!("border-{edge}-style");
            record_style_read(props, &style_name);
            let color_name = format!("border-{edge}-color");
            if props
                .iter()
                .find(|p| p.name == color_name)
                .and_then(|p| qml_hex_color_or_none(&p.value))
                .is_some()
            {
                record_style_read(props, &color_name);
            }
            continue;
        }
        let color_name = format!("border-{edge}-color");
        let c = props
            .iter()
            .find(|p| per_edge_border(&p.name) == Some((idx, "color")))
            .and_then(|p| {
                let color = qml_hex_color_or_none(&p.value)?;
                record_style_read(props, &color_name);
                Some(color)
            })
            .or_else(|| fallback_c.clone())
            .unwrap_or_else(|| "#808080".to_string());
        let (span, extent) = match *edge {
            "top" | "bottom" => (
                ["anchors.left: parent.left", "anchors.right: parent.right"],
                format!("height: {w}"),
            ),
            _ => (
                ["anchors.top: parent.top", "anchors.bottom: parent.bottom"],
                format!("width: {w}"),
            ),
        };
        out.push(format!("{pad}Rectangle {{"));
        out.push(format!("{pad}    color: \"{c}\""));
        out.push(format!("{pad}    {extent}"));
        for a in span {
            out.push(format!("{pad}    {a}"));
        }
        out.push(format!("{pad}    anchors.{edge}: parent.{edge}"));
        out.push(format!("{pad}}}"));
    }
    out
}

/// Map the pointer cursor values that Qt can represent directly on a
/// `HoverHandler`. Read recording happens only after a value maps, so a CSS
/// cursor Qt does not understand remains an explicit degradation.
fn qml_cursor_shape(props: &[StyleProp]) -> Option<&'static str> {
    let value = props
        .iter()
        .find(|prop| prop.name == "cursor")?
        .value
        .trim()
        .trim_matches('"');
    let shape = match value {
        "default" => "Qt.ArrowCursor",
        "pointer" => "Qt.PointingHandCursor",
        "text" => "Qt.IBeamCursor",
        "grab" => "Qt.OpenHandCursor",
        "grabbing" => "Qt.ClosedHandCursor",
        _ => return None,
    };
    record_style_read(props, "cursor");
    Some(shape)
}

fn needs_container_wrapper(props: &[StyleProp]) -> bool {
    has_any_padding(props)
        || style_prop(props, "background")
            .or_else(|| style_prop(props, "background-color"))
            .and_then(qml_hex_color_or_none)
            .is_some()
        || style_prop(props, "border-radius")
            .and_then(qml_px_or_none)
            .is_some()
        || style_prop(props, "border-color")
            .and_then(qml_hex_color_or_none)
            .is_some()
        || style_prop(props, "border-width")
            .and_then(qml_px_or_none)
            .is_some()
        // UI79 -- a part whose ONLY border is per-edge still needs the
        // Rectangle wrapper: the strips anchor to it, so without one
        // there is nothing to anchor to and the edge reaches nothing.
        || has_per_edge_border(props)
        // UI41, #12028 item 1 — `MultiEffect` needs a real paintable
        // element with an `id` to shadow; a `Row`/`Column`/`Stack` with
        // ONLY `elevation` set (no background/border/padding) would
        // otherwise stay a bare, un-wrapped RowLayout/ColumnLayout/Item
        // with nothing to attach the shadow to.
        || part_elevation_tier(props).is_some()
}

fn qml_font_family(v: &str) -> Option<String> {
    let family = v.trim().trim_matches('"');
    if family.is_empty() {
        None
    } else {
        Some(escape_qml_string(family))
    }
}

fn qml_font_family_literal(v: &str) -> Option<String> {
    qml_font_family(v).map(|family| format!("\"{family}\""))
}

fn qml_font_weight_is_bold(v: &str) -> Option<bool> {
    let weight = v.trim().trim_matches('"');
    match weight {
        "bold" | "bolder" => Some(true),
        "normal" | "lighter" => Some(false),
        _ => weight.parse::<u16>().ok().map(|n| n >= 600),
    }
}

fn qml_letter_spacing(props: &[StyleProp]) -> Option<String> {
    let raw = props
        .iter()
        .find(|prop| prop.name == "letter-spacing")?
        .value
        .trim()
        .trim_matches('"')
        .trim();
    let em = if raw == "0" {
        0.0
    } else {
        raw.strip_suffix("em")?.trim().parse::<f64>().ok()?
    };
    let pixels = if em == 0.0 {
        0.0
    } else {
        let font_size = props
            .iter()
            .rev()
            .find(|prop| prop.name == "font-size")
            .and_then(|prop| qml_font_pixel_size(&prop.value))?
            .parse::<f64>()
            .ok()?;
        em * font_size
    };
    if !pixels.is_finite() {
        return None;
    }
    record_style_read(props, "letter-spacing");
    Some(((pixels * 1_000_000.0).round() / 1_000_000.0).to_string())
}

fn qml_text_capitalization(props: &[StyleProp]) -> Option<&'static str> {
    let raw = props
        .iter()
        .find(|prop| prop.name == "text-transform")?
        .value
        .trim()
        .trim_matches('"')
        .trim();
    let capitalization = match raw {
        "uppercase" => "Font.AllUppercase",
        "none" => "Font.MixedCase",
        _ => return None,
    };
    record_style_read(props, "text-transform");
    Some(capitalization)
}

/// Width belongs to the outer text box, not to an inner painted label.
/// Validate every state before recording a read: mixed fill/scalar geometry
/// cannot be represented by a static attached layout flag.
fn qml_text_width_lines(props: &[StyleProp], layers: &[StateLayer<'_>]) -> Vec<String> {
    fn scalar(value: &str) -> Option<String> {
        let value = qml_px_or_none(value)?;
        (value.parse::<f64>().ok()? >= 0.0).then_some(value)
    }
    let raw = |props: &[StyleProp]| {
        props.iter().find(|p| p.name == "width").map(|p| p.value.clone())
    };
    let Some(base) = raw(props) else { return Vec::new(); };
    if base.trim().trim_matches('"') == "100%" {
        return if host_control_has_fill_width(props, layers) {
            vec!["Layout.fillWidth: true".to_string()]
        } else { Vec::new() };
    }
    if scalar(&base).is_none()
        || layers.iter().filter_map(|l| raw(l.props)).any(|v| scalar(&v).is_none())
    {
        return Vec::new();
    }
    let width = conditional_scalar_expr(
        style_prop(props, "width").and_then(scalar), layers, "width", "0", scalar,
    ).expect("validated base width");
    let mut lines = vec![format!("width: {width}"), format!("Layout.preferredWidth: {width}")];
    // A preferred width remains shrinkable in Qt Quick Layouts. Only the
    // conservative static non-shrink subset supplies an actual width floor;
    // general flex semantics remain diagnosed rather than claimed supported.
    if let Some(minimum) = static_delegate_min_width(props, layers) {
        lines.push(format!("Layout.minimumWidth: {minimum}"));
    }
    lines
}

fn qml_text_part_style_lines(props: &[StyleProp]) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(color) = style_prop(props, "color").and_then(qml_hex_color_or_none) {
        lines.push(format!("color: \"{color}\""));
    }
    if let Some(size) = style_prop(props, "font-size").and_then(qml_font_pixel_size) {
        lines.push(format!("font.pixelSize: {size}"));
    }
    if let Some(family) = style_prop(props, "font-family").and_then(qml_font_family) {
        lines.push(format!("font.family: \"{family}\""));
    }
    if let Some(is_bold) = style_prop(props, "font-weight").and_then(qml_font_weight_is_bold) {
        lines.push(format!("font.bold: {is_bold}"));
    }
    if let Some(spacing) = qml_letter_spacing(props) {
        lines.push(format!("font.letterSpacing: {spacing}"));
    }
    if let Some(capitalization) = qml_text_capitalization(props) {
        lines.push(format!("font.capitalization: {capitalization}"));
    }
    if let Some(align) = style_prop(props, "text-align").and_then(qml_text_align) {
        lines.push(format!("horizontalAlignment: {align}"));
    }
    lines
}

/// Give a styled `Text` the paint box that QML's bare `Text` cannot own.
///
/// Qt Quick `Text` has foreground/font properties but no background,
/// border, radius, or padding.  When a text part authors one of those
/// surface properties, keep the semantic/accessibility node as the inner
/// `Text` and introduce a `Rectangle` solely for paint and box geometry.
/// Text parts without a surface property retain their historical bare shape.
fn wrap_styled_text_surface_qml(
    node: &LayoutNode,
    depth: usize,
    ctx: &EmitCtx<'_>,
    text_qml: String,
) -> Option<String> {
    let part = node.part_name.as_deref()?;
    let props = ctx.part_styles.get(part).map(Vec::as_slice).unwrap_or(&[]);
    let state_layers = collect_state_layers(node, part, ctx.part_styles);
    let needs_wrapper = needs_container_wrapper(props)
        || state_layers
            .iter()
            .any(|layer| needs_container_wrapper(layer.props));
    if !needs_wrapper {
        return None;
    }

    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let nested = "    ".repeat(depth + 2);
    let (left, top, right, bottom) = qml_padding_edges(props);
    let paint_lines = qml_rectangle_paint_lines_with_states(props, &state_layers);
    let has_fixed_width = style_prop(props, "width")
        .and_then(qml_px_or_none)
        .is_some();
    let has_fixed_height = style_prop(props, "height")
        .and_then(qml_px_or_none)
        .is_some();
    let elevation = part_elevation_tier(props);
    let elevation_id = elevation.is_some().then(|| next_elevation_id(ctx));
    let content_id = next_content_id(ctx);

    let mut out = String::new();
    writeln!(out, "{pad}Rectangle {{").unwrap();
    if let Some(id) = &elevation_id {
        writeln!(out, "{inner}id: {id}").unwrap();
    }
    if ctx.cell_fill_children {
        writeln!(out, "{inner}anchors.fill: parent").unwrap();
    }
    for line in qml_layout_size_lines(props) {
        writeln!(out, "{inner}{line}").unwrap();
    }
    if !has_fixed_width {
        writeln!(
            out,
            "{inner}implicitWidth: {content_id}.implicitWidth + {left} + {right}"
        )
        .unwrap();
    }
    if !has_fixed_height {
        writeln!(
            out,
            "{inner}implicitHeight: {content_id}.implicitHeight + {top} + {bottom}"
        )
        .unwrap();
    }
    if paint_lines.iter().all(|line| !line.starts_with("color:")) {
        writeln!(out, "{inner}color: \"transparent\"").unwrap();
    }
    for line in &paint_lines {
        writeln!(out, "{inner}{line}").unwrap();
    }
    for line in qml_per_edge_border_lines(props, &inner) {
        writeln!(out, "{line}").unwrap();
    }

    for (index, line) in text_qml.lines().enumerate() {
        writeln!(out, "    {line}").unwrap();
        if index == 0 {
            writeln!(out, "{nested}id: {content_id}").unwrap();
            writeln!(out, "{nested}x: {left}").unwrap();
            writeln!(out, "{nested}y: {top}").unwrap();
        }
    }
    writeln!(out, "{pad}}}").unwrap();
    if let Some(id) = &elevation_id {
        out = qml_elevation_wrap(out, elevation, id, &pad);
    }
    Some(out)
}

fn emit_styled_layout_container_qml(
    node: &LayoutNode,
    depth: usize,
    ctx: &EmitCtx,
    element_name: &'static str,
) -> Result<Option<String>, PipelineEmitError> {
    if node.tag != "Row" && node.tag != "Column" && node.tag != "Stack" {
        return Ok(None);
    }
    let Some(part) = node.part_name.as_deref() else {
        return Ok(None);
    };
    let props = ctx.part_styles.get(part).map(Vec::as_slice).unwrap_or(&[]);
    let state_layers = collect_state_layers(node, part, ctx.part_styles);
    if props.is_empty() && state_layers.is_empty() {
        return Ok(None);
    }

    // QML layout primitives do not expose font properties, so authored
    // container weight has to travel through the emitter context to the
    // descendant Text. Keep the geometry flag from a surrounding styled
    // table cell, but do not introduce fill anchors for an ordinary Row or
    // Column such as TaskApp's status pills.
    let inherited_font_bold = props
        .iter()
        .find(|prop| prop.name == "font-weight")
        .and_then(|prop| qml_font_weight_is_bold(&prop.value));
    if inherited_font_bold.is_some() {
        record_style_read(props, "font-weight");
    }
    let inherited_ctx = inherited_font_bold.map(|font_bold| {
        let mut text_style = ctx.text_style.clone().unwrap_or_default();
        text_style.font_bold = Some(font_bold);
        ctx.with_text_style(Some(text_style))
    });
    let child_ctx = inherited_ctx.as_ref().unwrap_or(ctx);

    let pad = "    ".repeat(depth);
    let inner_pad = "    ".repeat(depth + 1);
    let layout_lines = qml_layout_container_lines_with_states(props, &state_layers);
    let child_alignment = qml_child_alignment_line(props, &node.tag);
    let needs_wrapper = needs_container_wrapper(props)
        || state_layers
            .iter()
            .any(|layer| needs_container_wrapper(layer.props));
    if !needs_wrapper {
        if layout_lines.is_empty()
            && child_alignment.is_none()
            && inherited_font_bold.is_none()
        {
            return Ok(None);
        }

        let is_stack = node.tag == "Stack";
        let parent = LayoutParent::of_container(&node.tag, spacing_of(&layout_lines));
        let children_qml = emit_qml_children_with_line(
            &node.children,
            depth + 1,
            is_stack,
            child_alignment.as_deref(),
            parent.as_ref(),
            child_ctx,
        )?;
        let mut out = String::new();
        writeln!(out, "{pad}{element_name} {{").unwrap();
        // UI21 §2.2, rule 1 -- a bare layout root binds to the component
        // root directly; there is no wrapper to stand between them.
        if binds_component_root(node, depth, ctx.part_styles) {
            for line in component_root_binding_lines(node, props, &children_qml, depth + 1) {
                writeln!(out, "{inner_pad}{line}").unwrap();
            }
        }
        for line in &layout_lines {
            writeln!(out, "{inner_pad}{line}").unwrap();
        }
        out.push_str(&children_qml);
        writeln!(out, "{pad}}}").unwrap();
        return Ok(Some(out));
    }

    let (pad_left, pad_top, pad_right, pad_bottom) = qml_padding_edges(props);
    let paint_lines = qml_rectangle_paint_lines_with_states(props, &state_layers);
    let has_fixed_width = style_prop(props, "width")
        .and_then(qml_px_or_none)
        .is_some();
    let has_fixed_height = style_prop(props, "height")
        .and_then(qml_px_or_none)
        .is_some();
    // UI41, #12028 item 1 — base props only (see `part_elevation_tier`'s
    // doc comment).
    let elevation = part_elevation_tier(props);
    let elevation_id = elevation.is_some().then(|| next_elevation_id(ctx));
    // UI79 -- when edge strips are present the wrapper's implicit size
    // must come from the CONTENT, not from `childrenRect`.
    //
    // A strip anchors to `parent`, so with `childrenRect` the wrapper's
    // height depends on the strip, whose position depends on the
    // wrapper's height. QML calls that out: "Binding loop detected for
    // property implicitHeight". Measured with the real `qml` runtime
    // offscreen -- the loop is invisible in the emitted text and the
    // control (same part, no strips) is clean.
    //
    // Naming the content layout and sizing from it breaks the cycle:
    // content -> strip -> childrenRect, with nothing feeding back.
    let content_id = has_per_edge_border(props).then(|| next_content_id(ctx));
    // UI21 §2.2, rules 1 and 2 -- a wrapped layout root binds the WRAPPER to
    // the component root, and the content layout to the wrapper, inset by
    // the padding. Both then size from the content's *implicit* size: with
    // `childrenRect` (or the content's actual geometry), wrapper size <-
    // content size <- wrapper size would loop whenever a consumer sizes the
    // component from its implicit size. The content needs an id for that;
    // the strip id is reused when there is one, and otherwise the root gets
    // a fixed name (there is only one root), so the numbered ids every
    // other wrapper allocates do not shift.
    let binds_root = binds_component_root(node, depth, ctx.part_styles);
    let content_id = match content_id {
        None if binds_root => Some(format!("{LAYOUT_ROOT_ID}Content")),
        other => other,
    };
    let parent =
        LayoutParent::of_container(&node.tag, spacing_of(&qml_layout_container_lines(props)));
    let children_qml = emit_qml_children_with_line(
        &node.children,
        depth + 2,
        node.tag == "Stack",
        child_alignment.as_deref(),
        parent.as_ref(),
        child_ctx,
    )?;
    let mut out = String::new();
    writeln!(out, "{pad}Rectangle {{").unwrap();
    if let Some(id) = &elevation_id {
        writeln!(out, "{inner_pad}id: {id}").unwrap();
    }
    if binds_root {
        for line in component_root_binding_lines(node, props, &children_qml, depth + 2) {
            writeln!(out, "{inner_pad}{line}").unwrap();
        }
    }
    for line in qml_layout_size_lines_with_states(props, &state_layers) {
        writeln!(out, "{inner_pad}{line}").unwrap();
    }
    if let Some(width) = static_delegate_min_width(props, &state_layers) {
        writeln!(out, "{inner_pad}Layout.minimumWidth: {width}").unwrap();
    }
    let (w_src, h_src) = match &content_id {
        Some(id) if binds_root => (
            format!("{id}.implicitWidth + {pad_left}"),
            format!("{id}.implicitHeight + {pad_top}"),
        ),
        Some(id) => (format!("{id}.x + {id}.width"), format!("{id}.y + {id}.height")),
        None => (
            "childrenRect.x + childrenRect.width".to_string(),
            "childrenRect.y + childrenRect.height".to_string(),
        ),
    };
    if !has_fixed_width {
        writeln!(out, "{inner_pad}implicitWidth: {w_src} + {pad_right}").unwrap();
    }
    if !has_fixed_height {
        writeln!(out, "{inner_pad}implicitHeight: {h_src} + {pad_bottom}").unwrap();
    }
    if paint_lines.iter().all(|line| !line.starts_with("color:")) {
        writeln!(out, "{inner_pad}color: \"transparent\"").unwrap();
    }
    for line in &paint_lines {
        writeln!(out, "{inner_pad}{line}").unwrap();
    }
    for line in qml_per_edge_border_lines(props, &inner_pad) {
        writeln!(out, "{line}").unwrap();
    }
    writeln!(out, "{inner_pad}{element_name} {{").unwrap();
    if let Some(id) = &content_id {
        writeln!(out, "{inner_pad}    id: {id}").unwrap();
    }
    if binds_root {
        // The padding as margins: the content fills the wrapper's padding
        // box, the CSS content box, so whatever the wrapper is given
        // reaches the content's children.
        writeln!(out, "{inner_pad}    anchors.fill: parent").unwrap();
        writeln!(out, "{inner_pad}    anchors.leftMargin: {pad_left}").unwrap();
        writeln!(out, "{inner_pad}    anchors.topMargin: {pad_top}").unwrap();
        writeln!(out, "{inner_pad}    anchors.rightMargin: {pad_right}").unwrap();
        writeln!(out, "{inner_pad}    anchors.bottomMargin: {pad_bottom}").unwrap();
    } else {
        writeln!(out, "{inner_pad}    x: {pad_left}").unwrap();
        writeln!(out, "{inner_pad}    y: {pad_top}").unwrap();
    }
    for line in qml_layout_container_lines(props)
        .into_iter()
        .filter(|line| line.starts_with("spacing:"))
    {
        writeln!(out, "{inner_pad}    {line}").unwrap();
    }
    out.push_str(&children_qml);
    writeln!(out, "{inner_pad}}}").unwrap();
    writeln!(out, "{pad}}}").unwrap();
    if let Some(id) = &elevation_id {
        out = qml_elevation_wrap(out, elevation, id, &pad);
    }
    Ok(Some(out))
}

/// Discover the camelCased column-widths slot from a `HostTable`'s
/// `HostTableColGroup > For (each: slot: <name>) { Col ... }` shape.
///
/// Mirrors the SwiftUI backend's `extract_table_context`. Returns `None`
/// when the structural match fails — cells then render without explicit
/// width threading (auto-sized), which is the pre-styling behaviour.
fn discover_col_widths_slot(host_table: &LayoutNode) -> Option<String> {
    for child in &host_table.children {
        if child.tag != "HostTableColGroup" {
            continue;
        }
        for cg_child in &child.children {
            if cg_child.tag != "For" {
                continue;
            }
            if !cg_child.children.iter().any(|n| n.tag == "Col") {
                continue;
            }
            if let Some(slot) = find_slot_ref_prop(cg_child, "each") {
                let camel = to_camel_case_first_lower(slot);
                if is_safe_identifier(&camel) {
                    return Some(camel);
                }
            }
        }
    }
    None
}

/// Emit the two property lines that give a childless-by-default QML
/// `Item` an intrinsic size derived from whatever it contains.
///
/// Why this is needed at all
/// -------------------------
/// QML's `Item` is the one container in QtQuick that has **no intrinsic
/// size**. `Rectangle`, `Text`, `Image`, every `QtQuick.Controls` widget,
/// and both positioners (`Row`/`Column`) and layouts (`RowLayout`/
/// `ColumnLayout`) all publish an `implicitWidth`/`implicitHeight`
/// computed from their content. A bare `Item` publishes `0 x 0` and does
/// **not** grow to fit its children — children are simply allowed to
/// paint outside it.
///
/// That matters because `implicitWidth`/`implicitHeight` is exactly the
/// channel a QML layout reads to decide how much room to give a child:
///
/// ```text
///   RowLayout                                 RowLayout
///   ├─ Item (0x0)   ← collapses               ├─ Item (implicit 88x40)
///   │  └─ Button (88x40, paints outside)      │  └─ Button (88x40)
///   └─ Item (0x0)   ← same x as the first     └─ Item (implicit 72x40)
/// ```
///
/// With no implicit size, every sibling is handed zero width, so they
/// all land at the same x and paint on top of each other. That is the
/// "collapsed and overlapping buttons" symptom.
///
/// Why `childrenRect` and not `<child>.implicitWidth`
/// --------------------------------------------------
/// `childrenRect` is the union of the children's *actual* geometry, so
/// it works uniformly no matter what the child turns out to be — a
/// `Controls.Button` (implicit-sized), a styled `Rectangle` (which this
/// emitter already gives a `childrenRect`-derived implicit size), a
/// `Loader` (which forwards the loaded item's implicit size), or several
/// siblings at once. Binding to one named child's `implicitWidth` would
/// need an `id` on a child whose element type we don't know, and would
/// report `0` for the very cases (`Item`-shaped containers) this is
/// meant to rescue.
///
/// The `x +` / `y +` terms make the box contain a child that sits at a
/// non-zero offset (the padding-inset shape this emitter produces for
/// styled boxes); for a child at the origin they are `0` and the
/// expression reduces to plain `childrenRect.width`/`.height`.
///
/// The binding-loop pitfall, and why we are clear of it
/// ----------------------------------------------------
/// `implicitWidth: childrenRect.width` is a genuine binding loop **when
/// a child anchors back to this item** — `parent.width` ← `implicitWidth`
/// ← `childrenRect.width` ← `child.width` ← `parent.width`. QML detects
/// it and prints a `QML Item: Binding loop detected` warning, and the
/// size is left indeterminate.
///
/// This emitter only ever anchors a child to its parent in these places,
/// none of which is a call site of this helper:
///
/// - children of a `Stack`, via [`inject_anchors_fill_parent`] — which
///   is why the `Stack` lowering deliberately does **not** call this;
/// - a styled cell's inner `Text`/`TextInput`, whose parent is a
///   `Rectangle` with its own explicit sizing;
/// - the dedicated host-primitive emitters (`HostSurface`, `Loader`
///   cell-fill, drag proxies), which size their wrappers explicitly.
///
/// The same reasoning is what makes the existing `For`-delegate sizing
/// (see [`emit_for_qml`]) safe; this helper generalises that fix.
fn content_sizing_lines(depth: usize) -> String {
    content_sizing_lines_avoiding(depth, &HashSet::new())
}

/// [`content_sizing_lines`], but skipping any dimension whose property
/// name is already declared on the same QML object.
///
/// A MIL slot named `implicit-width` camel-cases to `implicitWidth` and
/// is emitted as `property real implicitWidth: 0` on the root `Item`.
/// QML tolerates that on its own — the declaration simply shadows the
/// inherited property — but pairing it with our `implicitWidth: …`
/// binding on the *same object* is a hard load failure:
///
/// ```text
/// B.qml:8 Property value set multiple times
/// ```
///
/// (Verified against Qt 6.8.1: the shadowing declaration alone loads
/// `Ready`; adding the binding turns the whole component into an
/// `Error`.) Emitting the binding unconditionally would therefore break
/// a component that used to work, so the author's slot wins and we skip
/// that dimension. Only the root can hit this — slots are declared
/// nowhere else — but the filter is applied through one code path so the
/// invariant can't drift.
fn content_sizing_lines_avoiding(depth: usize, declared: &HashSet<String>) -> String {
    let pad = "    ".repeat(depth);
    let mut out = String::new();
    if !declared.contains("implicitWidth") {
        writeln!(
            out,
            "{pad}implicitWidth: childrenRect.x + childrenRect.width"
        )
        .unwrap();
    }
    if !declared.contains("implicitHeight") {
        writeln!(
            out,
            "{pad}implicitHeight: childrenRect.y + childrenRect.height"
        )
        .unwrap();
    }
    out
}

/// Compile a three-file Mosaic pipeline triple to a QML source file.
///
/// The `style` argument is inlined: styled `Box [part]` containers lower
/// to `Rectangle`s carrying the part's geometry, border, background, and
/// inner-text alignment/colour/font (see the mosstyle-inlining section
/// above). Unstyled boxes keep the bare `Item` shape.
pub fn from_pipeline(
    interface: &MosmodelComponent,
    layout: &LayoutDef,
    style: &StyleDef,
) -> Result<PipelineEmitResult, PipelineEmitError> {
    from_pipeline_with_runtime_policy(interface, layout, style, false)
}

// =====================================================================
// UI48 ENV2 (§7.10) — a layout variant is a root of its own
//
// `EngramApp.mll` and `EngramApp.touch.mll` are two layouts over one
// interface. On Qt each becomes a root QML type the shell's `QQuickView`
// can mount: `EngramApp` (EngramApp.qml) and `EngramAppTouch`
// (EngramApp.touch.qml, named in CMakeLists.txt).
//
// Unlike Compose, Flutter and SwiftUI, the variant's file declares the
// component's interface again -- its slot `property`s, its signals and the
// `mosaicEvent` routing, `applyMosaicResponse` -- and that is deliberate:
//
// - QML has no declaration a second file could import instead. A root's
//   properties are what the host sets and what the layout's bindings read
//   unqualified; the only way to share them is to inherit the default's
//   type, which would also inherit (and instantiate) the default's whole
//   visual tree.
// - Nothing collides. Kotlin, Dart and Swift put every file's top-level
//   names in one namespace, which is why a second `<C>Event` was an error
//   there. A QML file's declarations are members of its own type; the one
//   name a file adds to the module is its type name, which is what the
//   checks below guard.
// - Part of that surface depends on the layout. Signal names are allocated
//   against the controls that call them (a `toggle` called from a Button
//   becomes `mosaicEmitToggle`), and table models, the icon helper and the
//   drag scope exist only when the layout uses them.
//
// What the host sees is identical by construction: the same `.mil` through
// the same functions gives every root the same properties and the same
// `mosaicEvent` payloads (a test pins it), and the strict shell's slot and
// required-prop tables in main.cpp are emitted once.
// =====================================================================

/// The QML type a layout **variant**'s root is (UI48 §7.10, ENV2):
/// `EngramApp` + `touch` → `EngramAppTouch`. The same rule as Compose's
/// `<Component><Variant>` composable, Flutter's widget and SwiftUI's
/// `<Component><Variant>View`, so one variant has one name on every backend;
/// `None` for a variant name that could not become part of a QML type name.
///
/// ```text
/// variant        QML type (component EngramApp)
/// touch          EngramAppTouch
/// task-list      EngramAppTaskList
/// big_screen     EngramAppBigScreen
/// a--b, a b, é   (refused)
/// ```
pub fn variant_type_name(component: &str, variant: &str) -> Option<String> {
    // `-` and `_` both separate words (`discover_variants` admits both).
    let separator = |character: char| character == '-' || character == '_';
    let valid = !variant.is_empty()
        && variant
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || separator(character))
        && variant.split(separator).all(|part| !part.is_empty());
    if !valid {
        return None;
    }
    let pascal: String = variant
        .split(separator)
        .map(|part| {
            let mut characters = part.chars();
            let first = characters.next().expect("parts are non-empty");
            first.to_ascii_uppercase().to_string() + characters.as_str()
        })
        .collect();
    Some(format!("{component}{pascal}"))
}

/// The PascalCase names a generated Qt project's shell already owns, which a
/// layout variant's QML type may not take:
///
/// | declared in                    | names                                      |
/// |--------------------------------|--------------------------------------------|
/// | `main.cpp`                     | `MosaicTableModel`, `MosaicLayoutRule`     |
/// | `MosaicHost.h`                 | `MosaicHost`                               |
/// | `MosaicPlatformEffects.h`      | `MosaicFileDialogs`                        |
///
/// They are C++ classes, and a QML type does not enter the C++ namespace
/// today -- but the project is one namespace to the people reading it, and
/// `MosaicHost::registerTypes()` is the hook through which the shell
/// registers its own classes with QML, where a module type `MosaicHost`
/// (component `Mosaic` + variant `host`) would collide. The list is pinned
/// by an emitter test against both generated `main.cpp` shapes and by a
/// builder test against `mosaic-app-bindings`' headers, so a new public
/// class in either fails a test until it is listed.
pub const SHELL_RESERVED_NAMES: &[&str] = &[
    "MosaicTableModel",
    "MosaicLayoutRule",
    "MosaicHost",
    "MosaicFileDialogs",
];

/// How many native table models a layout's root takes (one per native
/// `HostTable`), so a shell with layout variants can allocate enough for
/// whichever root is showing ([`LayoutChoice::native_table_models`]).
pub fn native_table_model_count(layout: &LayoutDef) -> usize {
    count_native_table_models(&layout.root)
}

/// Emit one layout **variant**'s root (UI48 §7.10, ENV2): the same QML a
/// default layout gets, for `layout`, plus a line naming the variant and its
/// QML type. The file is written as `<Component>.<variant>.qml`; the shell's
/// `CMakeLists.txt` declares its type, `<Component><Variant>`
/// ([`variant_type_name`]). A variant whose type would be a name the default
/// layout or the shell already owns -- the component's own, or a
/// [`SHELL_RESERVED_NAMES`] entry -- is refused.
pub fn from_pipeline_variant(
    interface: &MosmodelComponent,
    layout: &LayoutDef,
    style: &StyleDef,
    variant: &str,
) -> Result<PipelineEmitResult, PipelineEmitError> {
    emit_root(interface, layout, style, false, Some(variant))
}

/// [`from_pipeline_variant`] under `options`' runtime policy: a
/// native-complete shell (`require_runtime`) mounts every root strictly --
/// `required property var mosaicHost`, events through
/// `handleRequiredEvent` -- so its variants must be emitted the same way as
/// its default. Project files come from the default layout's
/// [`from_pipeline_with_options`]; `emit_project` is ignored here.
pub fn from_pipeline_variant_with_options(
    interface: &MosmodelComponent,
    layout: &LayoutDef,
    style: &StyleDef,
    variant: &str,
    options: &EmitOptions,
) -> Result<PipelineEmitResult, PipelineEmitError> {
    emit_root(interface, layout, style, options.require_runtime, Some(variant))
}

/// The variant's QML type, or why it cannot have one. Shared by
/// [`from_pipeline_variant`] and the shell's own check of its choices.
fn checked_variant_type_name(component: &str, variant: &str) -> Result<String, PipelineEmitError> {
    // Both names are author-controlled, so a refusal repeats them bounded and
    // escaped.
    let echo = moslayout_compiler::echo_name;
    let type_name = variant_type_name(component, variant).ok_or_else(|| {
        PipelineEmitError::InvalidLayoutVariant(format!(
            "layout variant `{}` of {} cannot name a QML type",
            echo(variant),
            echo(component)
        ))
    })?;
    if type_name == component || SHELL_RESERVED_NAMES.contains(&type_name.as_str()) {
        return Err(PipelineEmitError::InvalidLayoutVariant(format!(
            "layout variant `{}` would name its QML type `{}`, which \
             {}'s default layout or the Qt shell already owns",
            echo(variant),
            echo(&type_name),
            echo(component)
        )));
    }
    Ok(type_name)
}

/// Check every layout choice before any of it is spliced into C++, CMake or
/// a `qmldir` (UI48 §7.10). The variant becomes a QML type name, a file name
/// and a C++ string literal; each condition a pair of C++ string literals.
/// So each must be exactly the shape the manifest produces: a variant whose
/// QML type [`checked_variant_type_name`] accepts, chosen once, an axis that
/// is a camelCase wire name (ASCII letters only) and a value of lowercase
/// letters and `-`. Nothing here can carry a quote, a backslash, a `?` or a
/// space.
///
/// "Chosen once" is keyed on the TYPE, not the variant string: `touch` and
/// `Touch`, or `task-list` and `task_list`, are two strings but one type
/// (`CardTouch`, `CardTaskList`), which the module would register twice.
/// (`discover_variants` refuses such pairs of files; this is the same guard
/// for a caller that builds the options itself.)
fn validate_layout_choices(
    component: &str,
    choices: &[LayoutChoice],
) -> Result<(), PipelineEmitError> {
    let axis_ok = |axis: &str| !axis.is_empty() && axis.chars().all(|c| c.is_ascii_alphabetic());
    let value_ok = |value: &str| {
        !value.is_empty() && value.chars().all(|c| c.is_ascii_lowercase() || c == '-')
    };
    let echo = moslayout_compiler::echo_name;
    let mut seen = HashSet::new();
    for choice in choices {
        let type_name = checked_variant_type_name(component, &choice.variant)?;
        if !seen.insert(type_name.clone()) {
            return Err(PipelineEmitError::InvalidLayoutVariant(format!(
                "layout variant `{}` of {} names `{}`, which another \
                 layout choice already names",
                echo(&choice.variant),
                echo(component),
                echo(&type_name)
            )));
        }
        if !choice
            .conditions
            .iter()
            .all(|(axis, value)| axis_ok(axis) && value_ok(value))
        {
            return Err(PipelineEmitError::InvalidLayoutVariant(format!(
                "layout variant `{}` of {} has a condition that is not a \
                 wire-name axis and a lowercase value",
                echo(&choice.variant),
                echo(component)
            )));
        }
    }
    Ok(())
}

fn from_pipeline_with_runtime_policy(
    interface: &MosmodelComponent,
    layout: &LayoutDef,
    style: &StyleDef,
    require_runtime: bool,
) -> Result<PipelineEmitResult, PipelineEmitError> {
    emit_root(interface, layout, style, require_runtime, None)
}

/// One root QML file: the default layout's (`variant` is `None`) or a layout
/// variant's (see [`from_pipeline_variant`]).
fn emit_root(
    interface: &MosmodelComponent,
    layout: &LayoutDef,
    style: &StyleDef,
    require_runtime: bool,
    variant: Option<&str>,
) -> Result<PipelineEmitResult, PipelineEmitError> {
    // 1. The three IRs must agree on the component name. The style IR's
    // `component_name` is allowed to differ when the style targets a
    // specific layout variant (UI23 §4); we therefore only validate
    // interface vs. layout here. This comes before every other check
    // (UI23 rule L2).
    if interface.component != layout.component_name {
        let (mosmodel, moslayout) =
            moslayout_compiler::echo_mismatched_names(&interface.component, &layout.component_name);
        return Err(PipelineEmitError::ComponentNameMismatch {
            mosmodel,
            moslayout,
        });
    }
    // The variant's QML type, checked before anything is written.
    let variant_type = variant
        .map(|variant| checked_variant_type_name(&interface.component, variant))
        .transpose()?;
    validate_typography(&layout.root)?;

    let name = &interface.component;
    let native_table_count = count_native_table_models(&layout.root);
    let signal_names =
        allocate_qml_signal_names(interface, &emit_call_scopes(&layout.root))?;
    let mut out = String::new();

    // 2. File header — banner + imports. Both QtQuick and
    // QtQuick.Layouts ship with Qt 6 by default and are version-
    // pinned so the generated file is reproducible.
    //
    // `QtQuick.Controls` is added conditionally: only when the
    // layout tree references a primitive that lowers to a Controls
    // element (today: `HostButton` → `Button`, `HostScroll` →
    // `ScrollView`). Importing Controls unconditionally is harmless at
    // runtime but adds a noticeable startup cost on resource-constrained
    // platforms, so we keep the import set minimal.
    writeln!(out, "// Auto-generated by mosaic-emit-qt. Do not edit.").unwrap();
    writeln!(out, "pragma ComponentBehavior: Bound").unwrap();
    writeln!(out, "import QtQuick").unwrap();
    writeln!(out, "import QtQuick.Layouts").unwrap();
    if tree_needs_controls_import(&layout.root) {
        writeln!(out, "import QtQuick.Controls").unwrap();
    }
    if layout_contains_tag(&layout.root, "HostSlider") {
        writeln!(out, "import QtQuick.Controls as MosaicControls").unwrap();
    }
    // UI39: only `line`/`curve`/`arc` `Path` kinds need `QtQuick.Shapes`
    // (`Shape`/`ShapePath`) — `circle` lowers to a plain `Rectangle`, which
    // needs no extra import. `layout_contains_tag` can't express this (it
    // only matches the tag, not `kind:`), hence the dedicated predicate.
    if tree_needs_shapes_import(&layout.root) {
        writeln!(out, "import QtQuick.Shapes").unwrap();
    }
    // UI41, #12028 item 1 — `elevation` is a style property, not a layout
    // tag, so it can't reuse `layout_contains_tag`/`tree_needs_*_import`'s
    // tree walk; gate the `MultiEffect` import on whether any part's base
    // props resolve to a real tier.
    if style
        .parts
        .iter()
        .any(|part| part_elevation_tier(&part.base).is_some())
    {
        writeln!(out, "import QtQuick.Effects").unwrap();
    }
    writeln!(out).unwrap();

    // 3. Open the root `Item`. See the module-level doc for why the root
    // wrapper is always `Item`.
    writeln!(out, "Item {{").unwrap();
    writeln!(out, "    id: mosaicRoot").unwrap();
    writeln!(out, "    // Component: {name}").unwrap();
    if let (Some(variant), Some(variant_type)) = (variant, &variant_type) {
        // UI48 §7.10: the only line a variant's root adds. Its type name is
        // declared in CMakeLists.txt, not here -- a QML file cannot name
        // itself -- so the reader is told where it comes from.
        writeln!(
            out,
            "    // Layout variant: {variant}, the QML type {variant_type} (UI48 §7.10)"
        )
        .unwrap();
    }
    // Slots become `property` declarations on this same root object, so a
    // slot that camel-cases onto one of the sizing property names must
    // suppress our binding for that dimension — see
    // [`content_sizing_lines_avoiding`].
    let root_declared: HashSet<String> = interface
        .slots
        .iter()
        .map(|s| to_camel_case_first_lower(&s.name))
        .collect();
    // The part-style map is needed this early only to ask whether the
    // layout root binds to this `Item` (UI21 §2.2): a bound root is read
    // through its implicit size, an unbound one through `childrenRect`.
    let mut part_styles = build_part_style_map(style);
    populate_slot_state_styles(&mut part_styles, style, &interface.slots);
    if binds_component_root(&layout.root, COMPONENT_ROOT_DEPTH, &part_styles) {
        out.push_str(&layout_root_sizing_lines_avoiding(&root_declared));
    } else {
        out.push_str(&content_sizing_lines_avoiding(1, &root_declared));
    }
    if require_runtime {
        writeln!(out, "    required property var mosaicHost").unwrap();
    } else {
        writeln!(out, "    property var mosaicHost: null").unwrap();
    }
    if native_table_count > 0 {
        writeln!(out, "    property var mosaicNativeTableModels: []").unwrap();
    }
    writeln!(out, "    property var lastHostIntent: null").unwrap();
    writeln!(out).unwrap();
    writeln!(out, "    function applyMosaicProps(props) {{").unwrap();
    writeln!(
        out,
        "        if (props === null || props === undefined) {{ return; }}"
    )
    .unwrap();
    writeln!(out, "        for (var key in props) {{").unwrap();
    writeln!(out, "            mosaicRoot[key] = props[key];").unwrap();
    writeln!(out, "        }}").unwrap();
    writeln!(out, "    }}").unwrap();
    writeln!(out).unwrap();
    writeln!(out, "    function applyMosaicResponse(response) {{").unwrap();
    writeln!(
        out,
        "        if (response === null || response === undefined) {{ return; }}"
    )
    .unwrap();
    writeln!(out, "        if (response.hostIntent !== undefined) {{").unwrap();
    writeln!(out, "            lastHostIntent = response.hostIntent;").unwrap();
    writeln!(out, "        }}").unwrap();
    writeln!(out, "        if (response.props !== undefined) {{").unwrap();
    writeln!(out, "            applyMosaicProps(response.props);").unwrap();
    writeln!(out, "            return;").unwrap();
    writeln!(out, "        }}").unwrap();
    writeln!(out, "        applyMosaicProps(response);").unwrap();
    writeln!(out, "    }}").unwrap();
    if layout_contains_tag(&layout.root, "Icon") {
        writeln!(out).unwrap();
        writeln!(out, "    function mosaicIconGlyph(name) {{").unwrap();
        writeln!(
            out,
            "        switch (String(name).trim().toLowerCase().replace(/_/g, \"-\")) {{"
        )
        .unwrap();
        writeln!(out, "        case \"add\": case \"plus\": return \"+\";").unwrap();
        writeln!(
            out,
            "        case \"close\": case \"dismiss\": case \"x\": return \"\\u00d7\";"
        )
        .unwrap();
        writeln!(out, "        case \"home\": return \"\\u2302\";").unwrap();
        writeln!(
            out,
            "        case \"refresh\": case \"reload\": return \"\\u21bb\";"
        )
        .unwrap();
        writeln!(
            out,
            "        case \"settings\": case \"gear\": return \"\\u2699\";"
        )
        .unwrap();
        writeln!(
            out,
            "        case \"star\": case \"favorite\": return \"\\u2605\";"
        )
        .unwrap();
        writeln!(out, "        default: return \"?\";").unwrap();
        writeln!(out, "        }}").unwrap();
        writeln!(out, "    }}").unwrap();
    }
    if layout_contains_tag(&layout.root, "HostDraggable")
        || layout_contains_tag(&layout.root, "HostDropTarget")
    {
        out.push_str(&emit_drag_scope_qml());
    }

    // 4. Properties — one `property` declaration per slot.
    if !interface.slots.is_empty() {
        writeln!(out).unwrap();
    }
    for slot in &interface.slots {
        out.push_str(&emit_slot_property(slot)?);
    }

    // 5. Signals — one `signal` declaration per emit.
    if !interface.emits.is_empty() {
        writeln!(out).unwrap();
    }
    for e in &interface.emits {
        out.push_str(&emit_signal_declaration(e, &signal_names)?);
    }
    if !interface.emits.is_empty() {
        writeln!(out, "    signal mosaicEvent(var event)").unwrap();
        if require_runtime {
            writeln!(
                out,
                "    onMosaicEvent: function(event) {{ applyMosaicResponse(mosaicHost.handleRequiredEvent(event)) }}"
            )
            .unwrap();
        } else {
            writeln!(
                out,
                "    onMosaicEvent: function(event) {{ applyMosaicResponse(mosaicHost ? mosaicHost.handleEvent(event) : null) }}"
            )
            .unwrap();
        }
        for e in &interface.emits {
            out.push_str(&emit_mosaic_event_handler(e, &signal_names)?);
        }
    }

    // 6. The layout tree. The part-style map built above seeds the
    // walker's context so styled `Box [part]` containers can inline their
    // mosstyle properties (geometry, border, background, text styling).
    //
    // #13007: a literal `group:` value shared by 2+ HostRadios anywhere
    // in the component gets a synthesized `ButtonGroup`. Computed once,
    // up front, so `emit_host_radio_qml` (deep in the recursive walk)
    // can look up its own group's id with no tree-shape awareness of
    // its own.
    let mut radio_group_counts: HashMap<String, usize> = HashMap::new();
    collect_radio_group_counts(&layout.root, &mut radio_group_counts);
    let radio_group_slugs: HashMap<String, String> = radio_group_counts
        .into_iter()
        .filter(|(_, count)| *count >= 2)
        .map(|(group, _)| (group.clone(), qml_radio_group_id(&group)))
        .collect();
    let ctx = EmitCtx {
        emits: &interface.emits,
        signal_names: &signal_names,
        part_styles: &part_styles,
        col_widths_slot: None,
        enclosing_index: None,
        enclosing_item: None,
        text_style: None,
        inherited: InheritedStyle::default(),
        cell_fill_children: false,
        next_drag_id: Rc::new(Cell::new(0)),
        next_table_id: Rc::new(Cell::new(0)),
        next_elevation_id: Rc::new(Cell::new(0)),
        next_box_child_id: Rc::new(Cell::new(0)),
        radio_group_slugs: &radio_group_slugs,
    };
    writeln!(out).unwrap();
    out.push_str(&emit_qml_tree(&layout.root, COMPONENT_ROOT_DEPTH, &ctx)?);

    // One `ButtonGroup { id: ... }` per qualifying group (#13007) — a
    // non-visual object, so declaring it as an extra child of the root
    // `Item` (after the real visual tree) is valid QML and doesn't
    // affect layout. Sorted for deterministic output.
    if !radio_group_slugs.is_empty() {
        let mut ids: Vec<&str> = radio_group_slugs.values().map(String::as_str).collect();
        ids.sort_unstable();
        ids.dedup();
        for id in ids {
            writeln!(out, "    ButtonGroup {{ id: {id} }}").unwrap();
        }
    }

    // 7. Close the root `Item`.
    writeln!(out, "}}").unwrap();

    Ok(PipelineEmitResult {
        output: out,
        component_name: name.clone(),
    })
}

// =====================================================================
// Property + signal section emitters
// =====================================================================

/// Emit one QML `property` declaration for a mosmodel slot.
///
/// Slot names are kebab-case in source; we convert them to camelCase for QML
/// (the convention is established in `mosaic-emit-react`, and matches QML's
/// own JavaScript-property style — `Layout.fillWidth`, `font.pixelSize`,
/// etc.).
fn emit_slot_property(slot: &SlotDecl) -> Result<String, PipelineEmitError> {
    let camel = to_camel_case_first_lower(&slot.name);
    validate_safe_identifier(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
    let (ty, default) = slot_type_to_qml(&slot.r#type);
    let mut out = String::new();
    writeln!(out, "    property {ty} {camel}: {default}").unwrap();
    Ok(out)
}

/// Emit one QML `signal` declaration for a mosmodel emit.
///
/// QML signals follow the same `on`-prefix stripping rule as React (see
/// UI24 §5 and the React backend's `pipeline.rs`). `onAvatarClick` lowers
/// to `signal avatarClick()`; QML host code connects via the standard
/// `onAvatarClick: { ... }` handler attribute (the leading `on` is
/// re-added automatically by Qt's name-mangling convention).
///
/// Parameterless emits produce `signal foo()`. Emits with a payload
/// produce one typed parameter per `EmitParam` — kebab-case → camelCase
/// — with the type chosen from the small `EmitPayloadType` enum.
fn emit_signal_declaration(
    emit: &EmitDecl,
    signal_names: &HashMap<String, String>,
) -> Result<String, PipelineEmitError> {
    let signal_name = qml_signal_name(&emit.name, signal_names)?;

    let params = if emit.params.is_empty() {
        String::new()
    } else {
        let parts: Vec<String> = emit
            .params
            .iter()
            .map(|p| {
                let field = to_camel_case_first_lower(&p.name);
                let ty = emit_payload_to_qml(&p.r#type);
                format!("{ty} {field}")
            })
            .collect();
        parts.join(", ")
    };

    let mut out = String::new();
    writeln!(out, "    signal {signal_name}({params})").unwrap();
    Ok(out)
}

fn emit_mosaic_event_handler(
    emit: &EmitDecl,
    signal_names: &HashMap<String, String>,
) -> Result<String, PipelineEmitError> {
    let signal_name = qml_signal_name(&emit.name, signal_names)?;
    let handler_name = qml_signal_handler_name(&signal_name);

    let mut fields = vec![format!("\"event\": \"{}\"", escape_qml_string(&emit.name))];
    let mut params = Vec::with_capacity(emit.params.len());
    for param in &emit.params {
        let field = to_camel_case_first_lower(&param.name);
        validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeEmitName)?;
        params.push(field.clone());
        fields.push(format!("\"{field}\": {field}"));
    }

    let mut out = String::new();
    writeln!(
        out,
        "    {handler_name}: function({}) {{ mosaicEvent({{ {} }}) }}",
        params.join(", "),
        fields.join(", ")
    )
    .unwrap();
    Ok(out)
}

fn qml_signal_handler_name(signal_name: &str) -> String {
    let mut chars = signal_name.chars();
    let Some(first) = chars.next() else {
        return "on".to_string();
    };
    let mut out = String::from("on");
    out.push(first.to_ascii_uppercase());
    out.extend(chars);
    out
}

// =====================================================================
// Layout tree walker
// =====================================================================

/// Walk a `LayoutNode` and produce the corresponding indented QML source.
///
/// Indentation is in units of 4 spaces per level (Qt Creator's default).
/// The `depth` argument is the *block depth from the root Item* — so the
/// outermost layout element starts at depth 1 (one level inside the root
/// wrapper).
fn emit_qml_tree(
    node: &LayoutNode,
    depth: usize,
    ctx: &EmitCtx,
) -> Result<String, PipelineEmitError> {
    // The UI29 *host* primitives (`HostInput`, `HostButton`) need
    // attribute lowering that depends on the moslayout props — slot refs
    // for `value`, emit refs for `onCommit`, etc. — none of which the
    // structural walker below can express. Those primitives get their
    // own emitter functions, mirroring the React backend's
    // `emit_input_jsx` carve-out for `Input`.
    record_part_reached(node, ctx);
    match node.tag.as_str() {
        "Input" => return emit_legacy_input_qml(node, depth, ctx),
        "HostInput" => return emit_host_input_qml(node, depth, ctx),
        "HostButton" => return emit_host_button_qml(node, depth, ctx),
        "HostDialog" => return emit_host_dialog_qml(node, depth, ctx),
        "HostSurface" => return emit_host_surface_qml(node, depth, ctx),
        "Icon" => return emit_icon_qml(node, depth, ctx),
        // UI39: the kernel drawing primitive. `circle`/`line`/`curve` land
        // here; `arc` is a stretch goal not yet implemented (falls through
        // to the "not yet supported" error inside emit_path_qml itself, not
        // a generic UnknownPrimitive from the tag dispatch, so the message
        // names the kind specifically). Dynamic per-node geometry (x/y/
        // width/height computed from cx/cy/r, etc.) can't be expressed by
        // `primitive_to_qml`'s static `QmlElement.builtin_lines`, so — like
        // every other primitive in this match — `Path` gets its own
        // emitter rather than a table entry.
        "Path" => return emit_path_qml(node, depth, ctx),
        "HostDraggable" => return emit_host_draggable_qml(node, depth, ctx),
        "HostDropTarget" => return emit_host_drop_target_qml(node, depth, ctx),

        // UI29-2 kernel — `HostCheckbox` and `HostRadio` lower to
        // QtQuick.Controls 2 `CheckBox` and `RadioButton`. Both
        // primitives carry full native a11y role, focus ring, and
        // keyboard semantics (Space toggles, arrow keys navigate radio
        // groups when wrapped in ButtonGroup) that composing from
        // QtQuick basics couldn't replicate.
        "HostCheckbox" => return emit_host_checkbox_qml(node, depth, ctx),
        "HostRadio" => return emit_host_radio_qml(node, depth, ctx),
        "HostSlider" => return emit_host_slider_qml(node, depth, ctx),
        // #13176 — `HostProgressRing` lowers to a hand-drawn determinate
        // arc (`Shape`/`ShapePath`/`PathAngleArc`, from `QtQuick.Shapes`):
        // Qt Quick Controls 2 has no off-the-shelf circular *determinate*
        // ring (`ProgressBar` is linear; `BusyIndicator`, used above for
        // the Icon spinner, is indeterminate-only with no `value`
        // property). See `emit_host_progress_ring_qml`'s doc comment for
        // the real-toolchain verification behind this approach.
        "HostProgressRing" => return emit_host_progress_ring_qml(node, depth, ctx),

        // UI29-4 kernel — `HostLink` lowers to a rich-text `Text`
        // with `onLinkActivated` (Qt has no first-class hyperlink
        // widget; `Text { textFormat: Text.RichText; text: "<a
        // href='...'>label</a>" }` is the idiomatic shape).
        // `HostTooltip` lowers to the `ToolTip.text` attached
        // property on any child. `HostNumberInput` lowers to
        // QtQuick.Controls 2 `TextField` plus `DoubleValidator`.
        "HostLink" => return emit_host_link_qml(node, depth, ctx),
        "HostTooltip" => return emit_host_tooltip_qml(node, depth, ctx),
        "HostNumberInput" => return emit_host_number_input_qml(node, depth, ctx),
        "HostNavigationSplit" => return emit_host_navigation_split_qml(node, depth, ctx),

        "HostTable" => return emit_host_table_qml(node, depth, ctx),
        // UI29 §3.1 — `For` meta-primitive: lower to a `Repeater` with an
        // `Item` delegate that re-exports `modelData` / `index` under the
        // author's chosen names.
        "For" => return emit_for_qml(node, depth, ctx),
        // UI29 §3.2 — `If` meta-primitive. When `If` appears as a *root*
        // node (no preceding sibling to pair with `Else`), it is emitted
        // as a single-Loader conditional with no else branch. The
        // `If`+`Else` sibling pairing happens in `emit_qml_children`
        // when walking a parent's children list.
        "If" => return emit_if_qml(node, None, depth, BranchHost::Plain, ctx),
        // UI29 §3.2 — a top-level `Else` (no preceding `If`) has no
        // semantic home. Emit a self-documenting QML comment rather
        // than erroring. Defensive: the grammar should prevent this,
        // but the emitter must not crash on malformed trees.
        "Else" => {
            let pad = "    ".repeat(depth);
            return Ok(format!("{pad}// orphan Else (no preceding If)\n"));
        }
        // Orphan sub-tags: `HostTableHead`/`HostTableBody`/`HostTableFoot`/
        // `HostTableColGroup` outside a `HostTable` parent have no semantic
        // home in QML. Emit a self-documenting comment rather than erroring
        // — keeps the emitter resilient to malformed input.
        "HostTableHead" | "HostTableBody" | "HostTableFoot" | "HostTableColGroup" => {
            let pad = "    ".repeat(depth);
            return Ok(format!("{pad}// orphan {} (outside HostTable)\n", node.tag));
        }
        _ => {}
    }

    let pad = "    ".repeat(depth);

    // ------------------------------------------------------------------
    // Styled cell `Box` path (mosstyle inlining).
    //
    // A `Box` carrying a `part_name` that the `.msl` styles lowers to a
    // `Rectangle` (not a bare `Item`) so the cell has a real size, a
    // border, a fill, and aligned text. The resolved [`CellTextStyle`] is
    // threaded into the children context so the cell's value — which
    // lives several levels deep inside an `If`/`Else` `Loader` — picks up
    // the alignment / colour / font when it renders.
    if node.tag == "Box" {
        if let Some(part) = &node.part_name {
            let has_base = ctx.part_styles.contains_key(part);
            let has_state = !collect_state_layers(node, part, ctx.part_styles).is_empty();
            // A width thread (column-widths slot + enclosing index) forces
            // the Rectangle even when the part itself carries no props, so
            // the fixed column width still lands.
            let has_width_thread = ctx.col_widths_slot.is_some() && ctx.enclosing_index.is_some();
            if has_base || has_state || has_width_thread {
                let styled = lower_styled_box(node, part, ctx);
                // UI41, #12028 item 1 — base props only (see
                // `part_elevation_tier`'s doc comment).
                let elevation = ctx
                    .part_styles
                    .get(part)
                    .and_then(|base| part_elevation_tier(base));
                let elevation_id = elevation.is_some().then(|| next_elevation_id(ctx));
                // Descend with the cell's text style in scope; the
                // enclosing index is cleared so a nested table doesn't
                // inherit this cell's width binding. `cell_fill_children`
                // makes the cell's direct body (If/Else Loaders or a plain
                // Text) fill the fixed-size Rectangle.
                let child_ctx = EmitCtx {
                    enclosing_index: None,
                    cell_fill_children: true,
                    ..ctx.with_text_style(if styled.text_style.is_empty() {
                        None
                    } else {
                        Some(styled.text_style)
                    })
                };
                // The children come first: the box's implicit size is read
                // from theirs (UI21 §2.2, rule 6).
                let children_qml = emit_qml_children(
                    &node.children,
                    depth + 1,
                    /* is_stack = */ false,
                    &child_ctx,
                )?;
                let base = ctx.part_styles.get(part).map(Vec::as_slice).unwrap_or(&[]);
                let (left, top, right, bottom) = qml_padding_edges(base);
                let measured = measure_box_children(&children_qml, depth + 1, &left, &top, ctx);
                let mut out = String::new();
                writeln!(out, "{pad}Rectangle {{").unwrap();
                if let Some(id) = &elevation_id {
                    writeln!(out, "{pad}    id: {id}").unwrap();
                }
                for line in content_box_size_lines(
                    &styled.rect_lines,
                    &measured.ids,
                    [&left, &top, &right, &bottom],
                ) {
                    writeln!(out, "{pad}    {line}").unwrap();
                }
                for line in &styled.rect_lines {
                    writeln!(out, "{pad}    {line}").unwrap();
                }
                out.push_str(&measured.children_qml);
                writeln!(out, "{pad}}}").unwrap();
                if let Some(id) = &elevation_id {
                    out = qml_elevation_wrap(out, elevation, id, &pad);
                }
                return Ok(out);
            }
        }
    }

    // Decompose the primitive into its QML element name and any built-in
    // properties (the small chunks of QML that always go on this element
    // regardless of the moslayout props — e.g. Spacer's `Layout.fillWidth`).
    let QmlElement {
        element_name,
        builtin_lines,
        is_text,
        is_image,
    } = primitive_to_qml(node)?;
    if let Some(styled_container) =
        emit_styled_layout_container_qml(node, depth, ctx, element_name)?
    {
        return Ok(styled_container);
    }

    // `Stack` (UI29 §3): a Z-axis container. QML has no direct ZStack
    // primitive; the idiomatic shape is an `Item` with each child
    // setting `anchors.fill: parent` so it occupies the full overlay
    // area. We carry an `is_stack` flag into the per-child loop so the
    // children get the anchor line *inside their own block*. (We could
    // alternatively set it from the parent side via `data:`, but the
    // child-side anchor is the canonical QML pattern.)
    let is_stack = node.tag == "Stack";

    // Children are emitted before this node's own header, because a layout
    // root's anchors depend on whether one of its children fills the main
    // axis (UI21 §2.2, rule 1). They are still written last.
    //
    // If this node is a `Stack`, each child must occupy the full parent
    // overlay area. We can't reach inside the child's generated block
    // from here without re-parsing, so we insert the anchor line as a
    // sibling using QML's `anchors.fill` *binding from the parent* —
    // but that doesn't exist; the property lives on the child. The
    // workable approach is to recurse normally and then post-process
    // each child block, inserting `anchors.fill: parent` immediately
    // after the child's opening `{`. This is mechanical string editing
    // on already-trusted output (we generated it), so it's safe.
    //
    // Children are walked through `emit_qml_children_with_line` rather
    // than a bare `for` so that `If`+`Else` sibling pairs are recognised
    // (UI29 §3.2), and so that a `Row` / `Column` hands its children the
    // `Layout.fill*` lines their styles ask of it (UI21 §2.2).
    // An unstyled layout writes no `spacing:` and keeps Qt's default.
    let parent = LayoutParent::of_container(&node.tag, None);
    let children_qml = emit_qml_children_with_line(
        &node.children,
        depth + 1,
        is_stack,
        None,
        parent.as_ref(),
        ctx,
    )?;

    let mut out = String::new();

    // Self-closing leaf with no children and no special handling — emit a
    // one-line `Foo { }`. Currently no primitive triggers this; every leaf
    // has either built-in lines, a `text`/`source` attribute, or children.
    // The branch exists for safety / future use.

    writeln!(out, "{pad}{element_name} {{").unwrap();
    if binds_component_root(node, depth, ctx.part_styles) {
        let props = part_style_props(node, ctx).unwrap_or(&[]);
        for line in component_root_binding_lines(node, props, &children_qml, depth + 1) {
            writeln!(out, "{pad}    {line}").unwrap();
        }
    }

    // An unstyled `Box` lowers to a bare `Item`, which has no intrinsic
    // size — the same gap the component root had (see
    // [`content_sizing_lines`]). Without this, a `Box`-rooted component
    // still reports `0 x 0` to its parent layout even though the root
    // `Item` now sizes to its children: the root faithfully measures a
    // child that itself measures nothing.
    //
    // The guards keep this to exactly the container case:
    //
    // - `element_name == "Item"` — every other lowering (`Rectangle`,
    //   `Text`, `RowLayout`, `ScrollView`, the Controls widgets) already
    //   publishes a content-derived implicit size of its own.
    // - `!is_stack` — a `Stack`'s children get `anchors.fill: parent`
    //   injected, so `childrenRect` here *would* be a binding loop.
    //   A Z-stack sizing itself to its overlay children is a separate
    //   problem that needs the children's *implicit* sizes, not their
    //   actual ones.
    // - non-empty `children` — a childless `Item` is `Spacer`, whose
    //   whole job is to be a zero-implicit-size flex filler
    //   (`Layout.fillWidth`/`fillHeight`). Sizing it to content would be
    //   a no-op at best and is semantically wrong at worst.
    let is_sizeless_container = element_name == "Item" && !is_stack && !node.children.is_empty();
    if is_sizeless_container {
        out.push_str(&content_sizing_lines(depth + 1));
    }

    let typography = if is_text { typography_lines(node, ctx) } else { Vec::new() };
    // #15155 -- FOUR sources can write into this one object: the live
    // typography binding, the node's own part style, the enclosing cell's
    // text style, and the primitive's built-in lines. A QML object assigns
    // each property once; a second assignment fails `qmlcachegen` and takes
    // the app's build with it. Ownership is settled once, most specific
    // first, rather than by a per-property filter.
    let builtin_owned: Vec<String> = builtin_lines.iter().map(|l| l.to_string()).collect();
    let cell_lines = if is_text {
        ctx.text_style
            .as_ref()
            .map(cell_text_style_lines)
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let text_part_lines = if is_text {
        part_style_props(node, ctx)
            .map(|props| {
                let mut lines = qml_text_part_style_lines(props);
                let layers = node.part_name.as_deref()
                    .map(|part| collect_state_layers(node, part, ctx.part_styles))
                    .unwrap_or_default();
                if !needs_container_wrapper(props)
                    && !layers.iter().any(|l| needs_container_wrapper(l.props))
                    && !ctx.cell_fill_children
                    && ctx.text_style.is_none()
                {
                    lines.extend(qml_text_width_lines(props, &layers));
                }
                lines
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let deduped = qml_dedupe_sources(&[
        &typography,
        &text_part_lines,
        &cell_lines,
        &builtin_owned,
    ]);

    // Built-in property lines (e.g. Spacer's `Layout.fillWidth: true`).
    for line in &deduped[3] {
        writeln!(out, "{pad}    {line}").unwrap();
    }

    // Text primitive: emit a `text: ...` line. Two sources:
    //  - `content: "literal"`  → `text: "literal"`
    //  - `content: slot: name` → `text: name`  (QML binds the bare
    //    identifier to the matching `property` declaration on the root
    //    `Item`, which is in scope at every depth inside the file).
    if is_text {
        // A `Text` rendered inside a styled cell fills the cell rectangle
        // and adopts the cell's alignment / colour / font / padding (see
        // [`CellTextStyle`]). Outside a styled cell, `ctx.text_style` is
        // `None` and the Text emits exactly as before.
        for line in &deduped[2] {
            writeln!(out, "{pad}    {line}").unwrap();
        }
        for line in &deduped[1] {
            writeln!(out, "{pad}    {line}").unwrap();
        }
        for line in &deduped[0] {
            writeln!(out, "{pad}    {line}").unwrap();
        }
        if let Some(line) = build_text_attribute(node) {
            writeln!(out, "{pad}    {line}").unwrap();
        }
        writeln!(out, "{pad}    {QML_PLAIN_TEXT}").unwrap();
        if let Some(line) = build_text_accessible_name_attribute(node) {
            writeln!(out, "{pad}    {line}").unwrap();
        }
        match find_keyword_prop(node, "a11y-role") {
            Some("heading") => {
                writeln!(out, "{pad}    Accessible.role: Accessible.Heading").unwrap();
            }
            Some("none") => {
                writeln!(out, "{pad}    Accessible.ignored: true").unwrap();
            }
            _ => {}
        }
        if matches!(find_keyword_prop(node, "a11y-hidden"), Some("true"))
            && !matches!(find_keyword_prop(node, "a11y-role"), Some("none"))
        {
            writeln!(out, "{pad}    Accessible.ignored: true").unwrap();
        }
    }

    // Image primitive: emit a `source: ...` line.
    if is_image {
        if let Some(line) = build_image_source_attribute(node) {
            writeln!(out, "{pad}    {line}").unwrap();
        }
    }

    // Children — emitted above, indented one level deeper.
    out.push_str(&children_qml);

    writeln!(out, "{pad}}}").unwrap();
    if is_text {
        if let Some(wrapped) = wrap_styled_text_surface_qml(node, depth, ctx, out.clone()) {
            return Ok(wrapped);
        }
    }
    Ok(out)
}

/// Build the QML property lines for a cell's inner `Text` (or
/// `TextInput`) from a [`CellTextStyle`]. The Text fills the cell
/// rectangle (`anchors.fill: parent`) and vertically centres so the
/// value sits in the middle of the row; horizontal alignment, colour,
/// font, and padding come from the part's `.msl` props.
fn cell_text_style_lines(ts: &CellTextStyle) -> Vec<String> {
    let mut lines = Vec::new();
    if ts.fill_parent {
        lines.push("anchors.fill: parent".to_string());
        if let Some(p) = &ts.padding {
            // Inset the content on all sides (padding), then let the
            // horizontal alignment push the text to the requested edge.
            lines.push(format!("anchors.margins: {p}"));
        }
        lines.push("verticalAlignment: Text.AlignVCenter".to_string());
        if let Some(a) = ts.horizontal_alignment {
            lines.push(format!("horizontalAlignment: {a}"));
        }
    }
    if let Some(c) = &ts.color {
        lines.push(format!("color: {c}"));
    }
    if ts.font_family_mono {
        lines.push("font.family: \"monospace\"".to_string());
    }
    if let Some(sz) = &ts.font_pixel_size {
        lines.push(format!("font.pixelSize: {sz}"));
    }
    if let Some(is_bold) = ts.font_bold {
        lines.push(format!("font.bold: {is_bold}"));
    }
    if ts.single_line_elide {
        lines.push("Layout.fillWidth: true".to_string());
        lines.push("wrapMode: Text.NoWrap".to_string());
        lines.push("elide: Text.ElideRight".to_string());
    }
    lines
}

/// Walk an ordered list of sibling layout nodes, emitting each one's
/// QML. Performs two extra things on top of a naive map-over-children:
///
/// 1. **`If`+`Else` pairing (UI29 §3.2).** When an `If` is followed
///    *immediately* by an `Else` sibling, the two are consumed
///    together and emitted as a paired `Loader { active: cond } /
///    Loader { active: !cond }` block. A bare `If` (next sibling is
///    not `Else`, or it's the last child) lowers to a single Loader.
///    A bare `Else` (no preceding `If` in the consumed-pair sense)
///    falls through to `emit_qml_tree`, which emits a `// orphan
///    Else …` comment.
/// 2. **`Stack` z-overlay injection.** When `is_stack` is `true`, each
///    emitted child block is post-processed to insert
///    `anchors.fill: parent` after the opening brace.
fn emit_qml_children(
    children: &[LayoutNode],
    depth: usize,
    is_stack: bool,
    ctx: &EmitCtx,
) -> Result<String, PipelineEmitError> {
    emit_qml_children_with_line(children, depth, is_stack, None, None, ctx)
}

/// [`emit_qml_children`], plus the two things only a layout parent knows.
///
/// - `child_line` -- one line every child receives (the parent's
///   `Layout.alignment`).
/// - `layout` -- `Some` when the parent is a `RowLayout` /
///   `ColumnLayout`. Each child then also receives the fills its own style
///   asks of that layout ([`layout_child_fill_lines`]): a lowered
///   `flex-grow`, and an axis-pinned `HostScroll`'s cross-axis fill
///   (UI21 §2.2, rules 3 and 4). An `If` child's multi-child branch body
///   copies the layout's axis and spacing (rule 7).
///
/// Why the parent writes these lines, not the child: `Layout.fillHeight`
/// is an attached property of the *enclosing* layout. The same `flex-grow`
/// under a `Box` (a plain `Item`) means nothing to QML, which accepts the
/// line and ignores it. Only the walker over a layout's children knows
/// that a layout is there to read it.
fn emit_qml_children_with_line(
    children: &[LayoutNode],
    depth: usize,
    is_stack: bool,
    child_line: Option<&str>,
    layout: Option<&LayoutParent>,
    ctx: &EmitCtx,
) -> Result<String, PipelineEmitError> {
    let mut out = String::new();
    // Rules 3 and 4 ask the parent layout for fills; a branch body's layout
    // (rule 7) is sized by its `Loader` and has no room to hand out.
    let main_axis = layout
        .filter(|parent| parent.lowers_fills)
        .map(|parent| parent.axis);
    let shared_grow = main_axis.and_then(|_| shared_flex_grow(children, ctx));
    // Where an `If` child's branch body will sit (UI21 §2.2, rule 7).
    let branch_host = match layout {
        Some(parent) => BranchHost::Layout(parent),
        None if is_stack => BranchHost::Stack,
        None => BranchHost::Plain,
    };
    let mut i = 0;
    while i < children.len() {
        let child = &children[i];
        // UI29 §3.2 — `If`+`Else` sibling pairing. We *only* pair when
        // the immediately-following sibling is `Else`; if the author
        // wrote `If { } Text { } Else { }`, the `Else` will be reached
        // standalone and emit a comment via the orphan-Else path in
        // `emit_qml_tree`.
        let child_qml = if child.tag == "If" {
            let else_sibling = children.get(i + 1).filter(|n| n.tag == "Else");
            if else_sibling.is_some() {
                i += 1; // consume the Else along with the If
            }
            emit_if_qml(child, else_sibling, depth, branch_host, ctx)?
        } else {
            emit_qml_tree(child, depth, ctx)?
        };

        // UI39: `Path` is the one primitive whose entire purpose is NOT
        // filling its container — it self-positions via its own geometry
        // props (cx/cy/r, x1/y1/x2/y2, ...), the same way the crescent-moon
        // worked example composites two differently-sized/offset circles in
        // one `Stack`. `anchors.fill: parent` would stretch it to the whole
        // Stack's bounding box and destroy that positioning; every other
        // Stack child wants exactly that full-bleed behavior (the UI29
        // z-overlay semantics `inject_anchors_fill_parent`'s doc comment
        // describes), so this is a narrow, primitive-specific exception,
        // not a change to Stack's general contract.
        let mut child_qml = child_qml;
        if let Some(line) = child_line {
            child_qml = inject_qml_child_line(&child_qml, depth, line);
        }
        if let Some(axis) = main_axis {
            for line in layout_child_fill_lines(child, axis, shared_grow, ctx) {
                // A child that already fills this axis (a `Spacer`, a
                // `HostSurface`, a `width: 100%` control) keeps its own
                // line: QML refuses a property assigned twice on one
                // object, and the meaning is the same either way.
                let property = line.split_once(':').map_or(line, |(name, _)| name);
                if !qml_block_assigns(&child_qml, depth, property) {
                    child_qml = inject_qml_child_line(&child_qml, depth, line);
                }
            }
        }
        if is_stack && child.tag != "Path" {
            out.push_str(&inject_anchors_fill_parent(&child_qml, depth));
        } else {
            out.push_str(&child_qml);
        }
        i += 1;
    }
    Ok(out)
}

// =====================================================================
// Layout growth and the component root (UI21 §2.2)
// =====================================================================
//
// A vertical `HostScroll` scrolls only inside a viewport shorter than its
// content. QML hands an item a size in exactly two ways -- anchors bind it to
// its parent, or a `RowLayout` / `ColumnLayout` sizes it through `Layout.*`
// attached properties -- and an item with neither keeps its implicit size,
// which for a `ScrollView` is its content's height. So the chain from the
// window down to the viewport must be bounded at every link:
//
// ```text
//   window ── SizeRootObjectToView ──► root Item            (the shell)
//   root Item ── anchors ──► mosaicLayoutRoot               (rule 1)
//   ColumnLayout ── Layout.fillHeight ──► ScrollView        (rule 3)
//   ColumnLayout ── Layout.fillWidth  ──► ScrollView        (rule 4)
// ```
//
// Before these rules only the first link existed for a `Column` shell, so
// Engram's screens (EN-6, #18477) laid out as tall as their content and never
// scrolled, while the same layout scrolled on every other native backend.

/// The axis a `RowLayout` / `ColumnLayout` stacks its children along.
///
/// The *main* axis is the one a CSS `flex-grow` grows along; the *cross*
/// axis is the other one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MainAxis {
    /// A `Row`: children side by side, growing in width.
    Horizontal,
    /// A `Column`: children stacked, growing in height.
    Vertical,
}

impl MainAxis {
    /// The axis of the layout a moslayout container lowers to, or `None`
    /// for a container that is not a Qt layout (`Box` and `Stack` are plain
    /// `Item`s, where `Layout.*` lines are accepted and ignored).
    fn of_container(tag: &str) -> Option<Self> {
        match tag {
            "Row" => Some(Self::Horizontal),
            "Column" => Some(Self::Vertical),
            _ => None,
        }
    }

    /// The attached-property line that makes a layout child take this
    /// axis's surplus.
    fn fill_line(self) -> &'static str {
        match self {
            Self::Horizontal => "Layout.fillWidth: true",
            Self::Vertical => "Layout.fillHeight: true",
        }
    }

    /// The Qt layout that stacks along this axis.
    fn layout_element(self) -> &'static str {
        match self {
            Self::Horizontal => "RowLayout",
            Self::Vertical => "ColumnLayout",
        }
    }
}

/// The `RowLayout` / `ColumnLayout` a run of children is emitted into, as
/// far as the children walker needs to know it.
///
/// | field          | read by                                             |
/// |----------------|-----------------------------------------------------|
/// | `axis`         | the fill rules (3, 4) and a branch body (rule 7)    |
/// | `spacing`      | a branch body, which repeats its parent's spacing   |
/// | `lowers_fills` | the fill rules; off inside a branch body's layout   |
struct LayoutParent {
    axis: MainAxis,
    /// The value of the layout's own `spacing:` line, or `None` when it
    /// writes none and keeps Qt's default.
    spacing: Option<String>,
    /// Whether a child's style may ask this layout for `Layout.fill*`
    /// (rules 3 and 4). A branch body's layout says no: its `Loader` sizes
    /// it to its content, so it has no surplus to hand out (rule 7).
    lowers_fills: bool,
}

impl LayoutParent {
    /// The layout a `Row` / `Column` lowers to, given the `spacing` it
    /// writes; `None` for any other container.
    fn of_container(tag: &str, spacing: Option<String>) -> Option<Self> {
        MainAxis::of_container(tag).map(|axis| Self {
            axis,
            spacing,
            lowers_fills: true,
        })
    }
}

/// The `spacing:` value in a container's generated property lines, if one
/// is there. Read back from the lines rather than recomputed from the
/// style, so the branch body can never disagree with its parent.
fn spacing_of(lines: &[String]) -> Option<String> {
    lines
        .iter()
        .find_map(|line| line.strip_prefix("spacing: "))
        .map(str::to_string)
}

/// What an `If` / `Else` branch body sits in, once its `Loader` is placed
/// (UI21 §2.2, rule 7). Only the walker over the parent's children knows.
#[derive(Clone, Copy)]
enum BranchHost<'a> {
    /// A `RowLayout` / `ColumnLayout`: the body stacks along its axis.
    Layout(&'a LayoutParent),
    /// A `Stack`: the walker anchors the `Loader` to the overlay.
    Stack,
    /// Anything else: a `Box`, a styled cell, a `For` delegate, a
    /// control's content, the component root.
    Plain,
}

/// A `flex-grow` value, parsed as CSS reads it: a finite number, which may
/// be zero. `None` for anything else (`auto`, `-1`, `NaN`), which has no
/// lowering and stays in the drop report.
fn flex_grow_value(props: &[StyleProp]) -> Option<f64> {
    props
        .iter()
        .find(|prop| prop.name == "flex-grow")?
        .value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value >= 0.0)
}

/// Does this child sit in the layout itself, or behind a wrapper?
///
/// `If` / `Else` lower to `Loader`s and `For` to a `Repeater` whose
/// delegates are the layout's real children. A `flex-grow` authored on a
/// node *inside* one of them cannot reach the layout, so it is not lowered.
fn is_direct_layout_child(child: &LayoutNode) -> bool {
    !matches!(child.tag.as_str(), "If" | "Else" | "For")
}

/// Whether every growing direct child of one layout authors the same
/// `flex-grow`.
///
/// Qt's fills are all-or-nothing: two filling siblings split the surplus
/// equally whatever CSS ratio they asked for. So `1` beside `1` is
/// expressed exactly, but `1` beside `2` is not -- both still fill, and the
/// property stays in the drop report because the 1:2 split is lost.
///
/// Returns `None` when nothing grows, `Some(true)` when the growers agree,
/// `Some(false)` when they do not.
fn shared_flex_grow(children: &[LayoutNode], ctx: &EmitCtx) -> Option<bool> {
    let mut grows = children
        .iter()
        .filter(|child| is_direct_layout_child(child))
        .filter_map(|child| part_style_props(child, ctx).and_then(flex_grow_value))
        .filter(|value| *value > 0.0);
    let first = grows.next()?;
    Some(grows.all(|value| value == first))
}

/// The `Layout.*` lines a direct child of a `RowLayout` / `ColumnLayout`
/// needs from its parent (UI21 §2.2, rules 3 and 4).
///
/// **`flex-grow`.**
///
/// | value               | lowering                        | report   |
/// |---------------------|---------------------------------|----------|
/// | positive, finite    | fill the layout's main axis     | consumed |
/// | same, unequal sibs  | fill the layout's main axis     | dropped  |
/// | `0`                 | nothing -- Qt does not grow     | consumed |
/// | negative / not a number | nothing                     | dropped  |
///
/// **An axis-pinned `HostScroll`.** UI61 pins a vertical viewport's content
/// to its own width (`contentWidth: availableWidth`). That makes its
/// implicit width a function of its width, which a layout resolves to 0, so
/// the viewport is laid out zero pixels wide. Filling the parent's *cross*
/// axis is the only width it can have -- and it is what CSS's default
/// `align-items: stretch` gives it on the web. The same holds for a
/// horizontal viewport in a `Row`. A viewport pinned along its parent's
/// *main* axis (a horizontal `HostScroll` in a `Column`) must not fill:
/// that would swallow the column's whole height (#16949). It is left as it
/// was.
fn layout_child_fill_lines(
    child: &LayoutNode,
    axis: MainAxis,
    shared_grow: Option<bool>,
    ctx: &EmitCtx,
) -> Vec<&'static str> {
    let mut lines = Vec::new();
    if !is_direct_layout_child(child) {
        return lines;
    }
    if let Some(props) = part_style_props(child, ctx) {
        match flex_grow_value(props) {
            Some(value) if value > 0.0 => {
                lines.push(axis.fill_line());
                // Unequal ratios fill but are not *expressed*; leaving the
                // property unread keeps that loss in the report.
                if shared_grow == Some(true) {
                    record_style_read(props, "flex-grow");
                }
            }
            // `flex-grow: 0` asks for exactly what a Qt layout child does by
            // default, so emitting nothing IS the lowering.
            Some(_) => record_style_read(props, "flex-grow"),
            None => {}
        }
    }
    if child.tag == "HostScroll" {
        match (ScrollAxis::of(child), axis) {
            (ScrollAxis::Vertical, MainAxis::Vertical) => lines.push("Layout.fillWidth: true"),
            (ScrollAxis::Horizontal, MainAxis::Horizontal) => lines.push("Layout.fillHeight: true"),
            _ => {}
        }
    }
    lines
}

/// Does any top-level block of an emitted child assign `property`?
///
/// `child_qml` is a child block the walker produced at `depth`, so its own
/// property lines sit at exactly `depth + 1` levels of indentation; anything
/// deeper belongs to a nested object. Mechanical, like
/// [`inject_qml_child_line`], and safe for the same reason: the emitter
/// wrote this text itself, one property per line.
fn qml_block_assigns(child_qml: &str, depth: usize, property: &str) -> bool {
    let inner_pad = "    ".repeat(depth + 1);
    child_qml.lines().any(|line| {
        line.strip_prefix(&inner_pad)
            .and_then(qml_top_level_property)
            .is_some_and(|name| name == property)
    })
}

/// The depth [`emit_root`] emits the layout root at: the one child of the
/// component's root `Item`. Nothing else in the walker starts there.
const COMPONENT_ROOT_DEPTH: usize = 1;

/// The QML id a bound layout root carries, so the root `Item` can read its
/// implicit size (UI21 §2.2, rule 2).
const LAYOUT_ROOT_ID: &str = "mosaicLayoutRoot";

/// Is this node the layout root, and one that binds to the component root
/// (UI21 §2.2, rule 1)?
///
/// Only a `Row` or `Column`: those lower to a Qt layout, whose implicit size
/// is computed from its children and so can be read back without a loop. An
/// `elevation` tier wraps the root in a `MultiEffect` host `Item` that owns
/// the root slot, so an elevated root keeps its old, unbound shape. Every
/// other root tag is unchanged.
fn binds_component_root(node: &LayoutNode, depth: usize, part_styles: &PartStyleMap) -> bool {
    depth == COMPONENT_ROOT_DEPTH
        && MainAxis::of_container(&node.tag).is_some()
        && node
            .part_name
            .as_deref()
            .and_then(|part| part_styles.get(part))
            .and_then(|props| part_elevation_tier(props))
            .is_none()
}

/// Does a direct child, among `children_qml` emitted at `child_depth`, fill
/// `axis`?
///
/// That is what decides whether the root may take the window's extent on
/// its main axis. A Qt layout with spare room and no child willing to grow
/// does not leave the room at the end, as CSS does: it spreads it *between*
/// the children. Three short children of an anchored 400px `ColumnLayout`
/// were measured at y = 50, 174 and 314. Binding is only safe when some
/// child absorbs the surplus.
fn direct_child_fills(children_qml: &str, child_depth: usize, axis: MainAxis) -> bool {
    let inner_pad = "    ".repeat(child_depth + 1);
    let line = axis.fill_line();
    children_qml
        .lines()
        .any(|l| l.strip_prefix(&inner_pad) == Some(line))
}

/// The lines that bind a layout root to the component root (UI21 §2.2,
/// rule 1): its id, then its anchors.
///
/// | root     | width (cross for a Column)  | height                          |
/// |----------|-----------------------------|---------------------------------|
/// | `Column` | always                      | when a direct child fills it    |
/// | `Row`    | when a direct child fills it| never                           |
///
/// A `Row` never takes the window's height because `RowLayout` centres its
/// children vertically: stretching the row would move them all to the
/// window's middle. An axis the author sized (`width` / `max-width`,
/// `height` / `max-height`) is the author's, so it is not bound either.
fn component_root_binding_lines(
    node: &LayoutNode,
    props: &[StyleProp],
    children_qml: &str,
    child_depth: usize,
) -> Vec<String> {
    let Some(axis) = MainAxis::of_container(&node.tag) else {
        return Vec::new();
    };
    let authored = |names: [&str; 2]| props.iter().any(|p| names.contains(&p.name.as_str()));
    let grows = direct_child_fills(children_qml, child_depth, axis);
    let width = !authored(["width", "max-width"]) && (axis == MainAxis::Vertical || grows);
    let height = !authored(["height", "max-height"]) && axis == MainAxis::Vertical && grows;

    let mut lines = vec![format!("id: {LAYOUT_ROOT_ID}")];
    if width && height {
        lines.push("anchors.fill: parent".to_string());
    } else if width {
        lines.push("anchors.left: parent.left".to_string());
        lines.push("anchors.right: parent.right".to_string());
    } else if height {
        lines.push("anchors.top: parent.top".to_string());
        lines.push("anchors.bottom: parent.bottom".to_string());
    }
    lines
}

/// The root `Item`'s implicit size when its layout root is bound (UI21
/// §2.2, rule 2).
///
/// It reads the layout root's *implicit* size, never `childrenRect`. A
/// consumer that places the component in its own layout sizes the root from
/// this value, and with `childrenRect` the chain would be a loop: root size
/// ← `childrenRect` ← the anchored child's size ← root size. A layout's
/// implicit size comes from its children's implicit sizes and never from
/// its own geometry, so this chain has no cycle.
///
/// Like [`content_sizing_lines_avoiding`], a dimension a slot already
/// declares on the root is skipped.
fn layout_root_sizing_lines_avoiding(declared: &HashSet<String>) -> String {
    let mut out = String::new();
    for dimension in ["implicitWidth", "implicitHeight"] {
        if !declared.contains(dimension) {
            writeln!(out, "    {dimension}: {LAYOUT_ROOT_ID}.{dimension}").unwrap();
        }
    }
    out
}

/// The element decomposition for one moslayout primitive.
struct QmlElement {
    /// The QML element name to open and close (`Item`, `RowLayout`, …).
    element_name: &'static str,
    /// Always-present property lines (e.g. `Layout.fillWidth: true`).
    builtin_lines: Vec<&'static str>,
    /// True iff this element supports a `text: ...` attribute filled from
    /// the `content` moslayout prop.
    is_text: bool,
    /// True iff this element supports a `source: ...` attribute filled
    /// from the `source` moslayout prop.
    is_image: bool,
}

/// Every `Text` that shows application data renders it as **plain text**.
///
/// A QtQuick `Text` defaults to `textFormat: Text.AutoText`: if the first line
/// "might be rich text" (`Qt::mightBeRichText` finds something tag-like), Qt
/// switches to `Text.StyledText` and *interprets* it. StyledText honours
/// `<font>`, `<b>`, `<br>`, `<a href>` and `<img src>` — so a task name, journal
/// title or search snippet containing `<img src="https://…">` would make the
/// QML engine fetch that URL when the row renders (a tracking beacon), and
/// `<font size=7 color=…>` could restyle or hide the text around it.
///
/// Every other backend already treats slot text as text (React/HTML escape,
/// SwiftUI uses `Text(verbatim:)`, Compose/Flutter/XAML take plain strings);
/// this line makes Qt agree. The one deliberate exception is `HostLink`, which
/// builds its own entity-escaped `<a>` payload and sets `Text.RichText`.
const QML_PLAIN_TEXT: &str = "textFormat: Text.PlainText";

/// Map a moslayout primitive tag to its QML element decomposition.
///
/// See the primitive lowering table at the top of this module for the
/// full mapping. Unknown primitives are rejected — letting them through
/// as a default `Item { }` would silently lose layout semantics.
fn primitive_to_qml(node: &LayoutNode) -> Result<QmlElement, PipelineEmitError> {
    let tag = node.tag.as_str();
    Ok(match tag {
        "Box" => QmlElement {
            element_name: "Item",
            builtin_lines: vec![],
            is_text: false,
            is_image: false,
        },
        "Row" => QmlElement {
            element_name: "RowLayout",
            builtin_lines: vec![],
            is_text: false,
            is_image: false,
        },
        "Column" => QmlElement {
            // NOTE (UI28 §2.2): UI28 introduces a *data* `Column` primitive
            // (column metadata for the new Grid). Today the only meaning of
            // the `Column` tag inside moslayout is the layout container,
            // so we lower it to `ColumnLayout` unconditionally. When UI28
            // lands, this branch will need to distinguish the two — most
            // likely by context: a `Column` inside a `Grid` is the data
            // primitive; everywhere else it is the layout container.
            element_name: "ColumnLayout",
            builtin_lines: vec![],
            is_text: false,
            is_image: false,
        },
        "Text" => QmlElement {
            element_name: "Text",
            builtin_lines: vec![],
            is_text: true,
            is_image: false,
        },
        "Spacer" => QmlElement {
            element_name: "Item",
            // Inside a RowLayout/ColumnLayout, a `Spacer` takes whatever
            // axis is the layout's growth axis. Setting both fillWidth and
            // fillHeight is the conservative choice — the layout uses only
            // the relevant one and ignores the other.
            builtin_lines: vec!["Layout.fillWidth: true", "Layout.fillHeight: true"],
            is_text: false,
            is_image: false,
        },
        "Image" => QmlElement {
            element_name: "Image",
            builtin_lines: vec![],
            is_text: false,
            is_image: true,
        },
        "Divider" => QmlElement {
            element_name: "Rectangle",
            builtin_lines: vec!["height: 1", "color: \"#888\"", "Layout.fillWidth: true"],
            is_text: false,
            is_image: false,
        },
        // UI29 §3 `Stack`: a Z-axis container. QML's idiomatic shape is
        // `Item { ... }` with each child setting `anchors.fill: parent`.
        // The anchoring is applied per-child by the tree walker (see
        // `emit_qml_tree`); the element itself is just an `Item`.
        //
        // Note: QtQuick has a `StackLayout` element from
        // `QtQuick.Layouts`, but its semantics are "show one child at a
        // time, switch with `currentIndex`" — that is *not* a Z-stack
        // overlay. The UI29 spec maps `Stack` to a true overlay (see
        // §4 row "Stack — z-axis / absolute container") so we use
        // `Item` + `anchors.fill: parent` on children.
        "Stack" => QmlElement {
            element_name: "Item",
            builtin_lines: vec![],
            is_text: false,
            is_image: false,
        },
        // UI29 §3 `HostScroll`: a scrollable viewport. QML's
        // `ScrollView` element from `QtQuick.Controls` accepts arbitrary
        // children directly and wraps them in a scrollable area, which
        // is exactly the semantics UI29 §4 specifies. We use it instead
        // of the lower-level `Flickable` because the wrapper is simpler
        // and the spec table calls it out as the preferred mapping.
        //
        // The `QtQuick.Controls` import is added conditionally at
        // the top of the file (see `tree_needs_controls_import`).
        "HostScroll" => QmlElement {
            element_name: "ScrollView",
            // UI61 -- the axis. Hiding a scrollbar is not the same as not
            // scrolling: `ScrollBar.policy: AlwaysOff` only removes the
            // BAR, and the content stays flickable on that axis. Pinning
            // the cross-axis content extent to the viewport's own
            // available extent is what actually leaves nothing to scroll,
            // so both lines are emitted together.
            builtin_lines: match ScrollAxis::of(node) {
                ScrollAxis::Vertical => vec![
                    "contentWidth: availableWidth",
                    "ScrollBar.horizontal.policy: ScrollBar.AlwaysOff",
                ],
                ScrollAxis::Horizontal => vec![
                    "contentHeight: availableHeight",
                    "ScrollBar.vertical.policy: ScrollBar.AlwaysOff",
                ],
                ScrollAxis::Both => vec![],
            },
            is_text: false,
            is_image: false,
        },
        // `Input`, `HostInput`, `HostButton`, `HostDialog`, `HostCheckbox`, and
        // `HostRadio` are handled by
        // their own emitters earlier in `emit_qml_tree`; reaching this
        // branch would be an internal logic error.
        "Input" | "HostInput" | "HostButton" | "HostDialog" | "HostCheckbox" | "HostRadio"
        | "HostSlider" | "HostLink" | "HostTooltip" | "HostNumberInput" | "HostDraggable"
        | "HostDropTarget" => {
            unreachable!(
                "host primitives with dedicated emitters should not reach primitive_to_qml"
            )
        }
        other => return Err(PipelineEmitError::UnknownPrimitive(other.to_string())),
    })
}

fn layout_contains_tag(node: &LayoutNode, tag: &str) -> bool {
    node.tag == tag
        || node
            .children
            .iter()
            .any(|child| layout_contains_tag(child, tag))
}

/// Capability predicate shared with the package degradation analyzer.
/// Keeping the report coupled to the same tag family as the emitter prevents
/// Qt from being declared complete if this lowering is ever narrowed again.
pub fn host_drag_drop_has_native_semantics(node: &LayoutNode) -> bool {
    matches!(node.tag.as_str(), "HostDraggable" | "HostDropTarget")
}

/// Emit one controller per generated component instance for UI35 drag/drop.
///
/// Pointer and keyboard drops both call `accept`, which is the only function
/// that invokes a target's authored `onDrop` payload. The target registry is a
/// child of the generated component, so two mounted component instances never
/// share keyboard cursors or announcements.
fn emit_drag_scope_qml() -> String {
    r#"
    Item {
        id: mosaicDragAnnouncer
        width: 0
        height: 0
        Accessible.role: Accessible.AlertMessage
        Accessible.name: "Drag and drop ready."
        function announce(message) {
            Accessible.name = message
            Accessible.announce(message, Accessible.Polite)
        }
    }
    QtObject {
        id: mosaicDragScope
        property var targets: []
        property var activeSource: null
        property var activeTarget: null
        property var pointerSource: null
        property var acceptedPointer: null
        property string announcement: "Drag and drop ready."

        function announce(message) {
            announcement = message
            mosaicDragAnnouncer.announce(message)
        }
        function registerTarget(target) {
            if (targets.indexOf(target) < 0)
                targets = targets.concat([target])
        }
        function unregisterTarget(target) {
            var next = targets.slice()
            var index = next.indexOf(target)
            if (index >= 0) next.splice(index, 1)
            targets = next
            if (activeTarget === target) activeTarget = null
        }
        function canAccept(target, source) {
            if (!target || !source || source.mosaicDragOwner !== mosaicDragScope)
                return false
            if (target.mosaicDropDisabled) return false
            var kinds = target.mosaicAcceptsKinds
            return kinds === null || kinds === undefined || kinds.indexOf(source.mosaicDragKind) >= 0
        }
        function accept(target, source, position) {
            if (!canAccept(target, source)) return false
            acceptedPointer = source
            target.mosaicDropAccepted(source, position)
            announce("Dropped " + source.mosaicDragLabel + " on " + target.mosaicDropKey + ".")
            return true
        }
        function startPointer(source) {
            if (activeSource !== null) cancel()
            pointerSource = source
            acceptedPointer = null
            source.mosaicDragStarted()
            announce("Grabbed " + source.mosaicDragLabel + ".")
        }
        function finishPointer(source) {
            var dropped = acceptedPointer === source
            acceptedPointer = null
            pointerSource = null
            if (!dropped) announce("Cancelled drag.")
            source.mosaicDragEnded(dropped)
            return dropped
        }
        function grab(source) {
            if (activeSource !== null || pointerSource !== null) return false
            activeSource = source
            activeTarget = null
            source.mosaicDragStarted()
            announce("Grabbed " + source.mosaicDragLabel + ". Use arrow keys to choose a target, then press Space or Enter to drop.")
            return true
        }
        function step(delta) {
            if (activeSource === null) return false
            var eligible = []
            for (var i = 0; i < targets.length; ++i) {
                if (canAccept(targets[i], activeSource)) eligible.push(targets[i])
            }
            if (eligible.length === 0) {
                announce("No available drop targets.")
                return true
            }
            var previous = activeTarget
            var index = previous === null ? -1 : eligible.indexOf(previous)
            index = (index + delta + eligible.length) % eligible.length
            var next = eligible[index]
            if (previous !== next) {
                if (previous !== null) previous.mosaicDragLeave(activeSource)
                next.mosaicDragEnter(activeSource)
            }
            next.mosaicDropHover(activeSource, "into")
            activeTarget = next
            announce("Move to " + next.mosaicDropKey + ", position " + (index + 1) + " of " + eligible.length + ".")
            return true
        }
        function drop() {
            if (activeSource === null || activeTarget === null) return false
            var source = activeSource
            if (!accept(activeTarget, source, "into")) return false
            activeSource = null
            activeTarget = null
            acceptedPointer = null
            source.mosaicDragEnded(true)
            return true
        }
        function toggle(source) {
            if (activeSource === null) return grab(source)
            if (drop()) return true
            return cancel()
        }
        function cancel() {
            if (activeSource !== null) {
                var source = activeSource
                if (activeTarget !== null) activeTarget.mosaicDragLeave(source)
                activeSource = null
                activeTarget = null
                acceptedPointer = null
                announce("Cancelled drag.")
                source.mosaicDragEnded(false)
                return true
            }
            if (pointerSource !== null) {
                pointerSource.mosaicCancelPointerDrag()
                return true
            }
            return false
        }
    }
"#
    .to_string()
}

fn next_drag_id(ctx: &EmitCtx<'_>, stem: &str) -> String {
    let value = ctx.next_drag_id.get();
    ctx.next_drag_id.set(value + 1);
    format!("mosaic{stem}{value}")
}

/// Native Qt Quick drag source. `DragHandler` observes mouse, touch, and pen
/// input and drives a one-pixel proxy carrying Qt's `Drag` attached object.
/// The wrapper remains in layout, so dragging never mutates application data.
fn emit_host_draggable_qml(
    node: &LayoutNode,
    depth: usize,
    ctx: &EmitCtx<'_>,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let nested = "    ".repeat(depth + 2);
    let source_id = next_drag_id(ctx, "DragSource");
    let content_id = format!("{source_id}Content");
    let proxy_id = format!("{source_id}Proxy");
    let handler_id = format!("{source_id}Handler");
    let props = part_style_props(node, ctx).unwrap_or(&[]);
    let styled_surface = needs_container_wrapper(props)
        || style_prop(props, "gap").and_then(qml_px_or_none).is_some();
    let (pad_left, pad_top, pad_right, pad_bottom) = qml_padding_edges(props);
    let paint_lines = qml_rectangle_paint_lines(props);
    let has_fixed_width = style_prop(props, "width")
        .and_then(qml_px_or_none)
        .is_some();
    let has_fixed_height = style_prop(props, "height")
        .and_then(qml_px_or_none)
        .is_some();
    let cursor_shape = qml_cursor_shape(props);
    let elevation = part_elevation_tier(props);
    let inherited_color = lowered_style_prop(props, "color", qml_hex_color_or_none)
        .map(|color| format!("\"{color}\""));
    let inherited_font_size = lowered_style_prop(props, "font-size", qml_font_pixel_size);
    let single_line_elide = lowers_single_line_ellipsis(props);
    let inherited_text_ctx = if inherited_color.is_some()
        || inherited_font_size.is_some()
        || single_line_elide
    {
        let mut text_style = ctx.text_style.clone().unwrap_or_default();
        if inherited_color.is_some() {
            text_style.color = inherited_color;
        }
        if inherited_font_size.is_some() {
            text_style.font_pixel_size = inherited_font_size;
        }
        text_style.single_line_elide = single_line_elide;
        Some(ctx.with_text_style(Some(text_style)))
    } else {
        None
    };
    let child_ctx = inherited_text_ctx.as_ref().unwrap_or(ctx);
    let key = qml_drag_text_expr(node, "drag-key", "\"\"")?;
    let kind = qml_drag_text_expr(node, "drag-kind", "\"\"")?;
    let label = qml_drag_text_expr(node, "drag-label", &key)?;
    let disabled = qml_drag_disabled_expr(node, "drag-disabled")?;
    let start = qml_drag_event_call(
        node,
        "onDragStart",
        ctx,
        &[("key", "mosaicDragKey"), ("kind", "mosaicDragKind")],
    )?
    .unwrap_or_default();
    let end = qml_drag_event_call(
        node,
        "onDragEnd",
        ctx,
        &[
            ("key", "mosaicDragKey"),
            ("kind", "mosaicDragKind"),
            ("dropped", "dropped"),
        ],
    )?
    .unwrap_or_default();

    let mut out = String::new();
    let surface_type = if styled_surface { "Rectangle" } else { "Item" };
    writeln!(out, "{pad}{surface_type} {{").unwrap();
    writeln!(out, "{inner}id: {source_id}").unwrap();
    for line in qml_layout_size_lines(props) {
        writeln!(out, "{inner}{line}").unwrap();
    }
    if !has_fixed_width {
        writeln!(
            out,
            "{inner}implicitWidth: {content_id}.implicitWidth + {pad_left} + {pad_right}"
        )
        .unwrap();
    }
    if !has_fixed_height {
        writeln!(
            out,
            "{inner}implicitHeight: {content_id}.implicitHeight + {pad_top} + {pad_bottom}"
        )
        .unwrap();
    }
    if styled_surface {
        if paint_lines.iter().all(|line| !line.starts_with("color:")) {
            writeln!(out, "{inner}color: \"transparent\"").unwrap();
        }
        for line in &paint_lines {
            writeln!(out, "{inner}{line}").unwrap();
        }
        for line in qml_per_edge_border_lines(props, &inner) {
            writeln!(out, "{line}").unwrap();
        }
    }
    if single_line_elide {
        writeln!(out, "{inner}clip: true").unwrap();
    }
    writeln!(out, "{inner}property var mosaicDragOwner: mosaicDragScope").unwrap();
    writeln!(out, "{inner}property string mosaicDragKey: String({key})").unwrap();
    writeln!(out, "{inner}property string mosaicDragKind: String({kind})").unwrap();
    writeln!(
        out,
        "{inner}property string mosaicDragLabel: String({label})"
    )
    .unwrap();
    writeln!(out, "{inner}property bool mosaicDragDisabled: {disabled}").unwrap();
    writeln!(out, "{inner}activeFocusOnTab: !mosaicDragDisabled").unwrap();
    writeln!(out, "{inner}Accessible.role: Accessible.Button").unwrap();
    writeln!(out, "{inner}Accessible.name: mosaicDragLabel").unwrap();
    writeln!(
        out,
        "{inner}Accessible.description: mosaicDragScope.announcement"
    )
    .unwrap();
    writeln!(out, "{inner}Accessible.focusable: !mosaicDragDisabled").unwrap();
    writeln!(
        out,
        "{inner}Accessible.onPressAction: mosaicDragScope.toggle({source_id})"
    )
    .unwrap();
    writeln!(out, "{inner}function mosaicDragStarted() {{ {start} }}").unwrap();
    writeln!(out, "{inner}function mosaicDragEnded(dropped) {{ {end} }}").unwrap();
    writeln!(
        out,
        "{inner}function mosaicCancelPointerDrag() {{ {proxy_id}.Drag.cancel() }}"
    )
    .unwrap();
    writeln!(out, "{inner}Keys.onPressed: function(event) {{").unwrap();
    writeln!(out, "{nested}var handled = false").unwrap();
    writeln!(
        out,
        "{nested}if (event.key === Qt.Key_Escape) handled = mosaicDragScope.cancel()"
    )
    .unwrap();
    writeln!(out, "{nested}else if (event.key === Qt.Key_Space || event.key === Qt.Key_Return || event.key === Qt.Key_Enter) handled = !mosaicDragDisabled && mosaicDragScope.toggle({source_id})").unwrap();
    writeln!(
        out,
        "{nested}else if (event.key === Qt.Key_Down) handled = mosaicDragScope.step(1)"
    )
    .unwrap();
    writeln!(
        out,
        "{nested}else if (event.key === Qt.Key_Up) handled = mosaicDragScope.step(-1)"
    )
    .unwrap();
    writeln!(out, "{nested}else if (event.key === Qt.Key_Right) handled = mosaicDragScope.step(LayoutMirroring.enabled ? -1 : 1)").unwrap();
    writeln!(out, "{nested}else if (event.key === Qt.Key_Left) handled = mosaicDragScope.step(LayoutMirroring.enabled ? 1 : -1)").unwrap();
    writeln!(out, "{nested}if (handled) event.accepted = true").unwrap();
    writeln!(out, "{inner}}}").unwrap();
    writeln!(out, "{inner}ColumnLayout {{").unwrap();
    writeln!(out, "{nested}id: {content_id}").unwrap();
    if styled_surface {
        writeln!(out, "{nested}x: {pad_left}").unwrap();
        writeln!(out, "{nested}y: {pad_top}").unwrap();
        if let Some(gap) = style_prop(props, "gap").and_then(qml_px_or_none) {
            writeln!(out, "{nested}spacing: {gap}").unwrap();
        }
    } else {
        writeln!(out, "{nested}anchors.fill: parent").unwrap();
    }
    out.push_str(&emit_qml_children(
        &node.children,
        depth + 2,
        false,
        child_ctx,
    )?);
    writeln!(out, "{inner}}}").unwrap();
    writeln!(out, "{inner}Item {{").unwrap();
    writeln!(out, "{nested}id: {proxy_id}").unwrap();
    writeln!(out, "{nested}width: 1").unwrap();
    writeln!(out, "{nested}height: 1").unwrap();
    writeln!(out, "{nested}opacity: 0").unwrap();
    writeln!(out, "{nested}Drag.dragType: Drag.Automatic").unwrap();
    writeln!(out, "{nested}Drag.active: {handler_id}.active").unwrap();
    writeln!(out, "{nested}Drag.source: {source_id}").unwrap();
    writeln!(out, "{nested}Drag.keys: [{source_id}.mosaicDragKind]").unwrap();
    writeln!(out, "{nested}Drag.supportedActions: Qt.MoveAction").unwrap();
    writeln!(out, "{nested}Drag.mimeData: ({{ \"application/x-mosaic-drag-key\": {source_id}.mosaicDragKey, \"application/x-mosaic-drag-kind\": {source_id}.mosaicDragKind }})").unwrap();
    writeln!(
        out,
        "{nested}Drag.onDragStarted: mosaicDragScope.startPointer({source_id})"
    )
    .unwrap();
    writeln!(out, "{nested}Drag.onDragFinished: function(action) {{ mosaicDragScope.finishPointer({source_id}); x = 0; y = 0 }}").unwrap();
    writeln!(out, "{inner}}}").unwrap();
    writeln!(out, "{inner}DragHandler {{").unwrap();
    writeln!(out, "{nested}id: {handler_id}").unwrap();
    writeln!(out, "{nested}target: {proxy_id}").unwrap();
    writeln!(out, "{nested}enabled: !{source_id}.mosaicDragDisabled").unwrap();
    writeln!(out, "{inner}}}").unwrap();
    if let Some(shape) = cursor_shape {
        writeln!(out, "{inner}HoverHandler {{").unwrap();
        writeln!(out, "{nested}cursorShape: {shape}").unwrap();
        writeln!(out, "{inner}}}").unwrap();
    }
    writeln!(out, "{pad}}}").unwrap();
    // UI41, #12028 item 1 — `HostDraggable`'s own part (e.g. TaskApp's
    // `board-card`/`board-card-crit`) styles this drag surface directly,
    // and it already carries a real `id:` (`source_id`, allocated above for
    // the drag machinery), so no separate id-allocation is needed here —
    // unlike XAML, which hit a real XamlCompiler bug on this exact
    // primitive and needed a `DependencyProperty` workaround, Qt's
    // `MultiEffect` has no such restriction: any `id`'d item, including
    // this custom drag surface, works as a shadow source. Base props only
    // (see `part_elevation_tier`'s doc comment).
    out = qml_elevation_wrap(out, elevation, &source_id, &pad);
    Ok(out)
}

/// Native Qt Quick drop sink. Pointer and keyboard releases both route through
/// `mosaicDragScope.accept`, so payload construction and accepted state cannot
/// diverge.
fn emit_host_drop_target_qml(
    node: &LayoutNode,
    depth: usize,
    ctx: &EmitCtx<'_>,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let nested = "    ".repeat(depth + 2);
    let target_id = next_drag_id(ctx, "DropTarget");
    let content_id = format!("{target_id}Content");
    let target_key = qml_drag_text_expr(node, "drop-key", "\"\"")?;
    let disabled = qml_drag_disabled_expr(node, "drop-disabled")?;
    let accepts = qml_drag_accepts_expr(node)?.unwrap_or_else(|| "null".to_string());
    let enter_values = [
        ("key", "source.mosaicDragKey"),
        ("kind", "source.mosaicDragKind"),
    ];
    let drop_values = [
        ("key", "source.mosaicDragKey"),
        ("kind", "source.mosaicDragKind"),
        ("targetKey", "mosaicDropKey"),
        ("position", "position"),
    ];
    let enter = qml_drag_event_call(node, "onDragEnter", ctx, &enter_values)?.unwrap_or_default();
    let leave = qml_drag_event_call(node, "onDragLeave", ctx, &enter_values)?.unwrap_or_default();
    let hover = qml_drag_event_call(node, "onDropHover", ctx, &drop_values)?.unwrap_or_default();
    let drop_call = qml_drag_event_call(node, "onDrop", ctx, &drop_values)?.unwrap_or_default();

    let mut out = String::new();
    writeln!(out, "{pad}Item {{").unwrap();
    writeln!(out, "{inner}id: {target_id}").unwrap();
    writeln!(out, "{inner}implicitWidth: {content_id}.implicitWidth").unwrap();
    writeln!(out, "{inner}implicitHeight: {content_id}.implicitHeight").unwrap();
    // Empty content must not erase an authored landing zone. Keep the floor
    // on the outer Item: DropArea fills that Item, not the inner layout.
    // A state-dependent minimum is outside this static bridge.
    if let Some(part) = node.part_name.as_deref().filter(|_| {
        part_style_props(node, ctx).is_some_and(|props| props.iter().any(|prop| prop.name == "min-height"))
    }) {
        let props = part_style_props(node, ctx).unwrap_or(&[]);
        let layers = collect_state_layers(node, part, ctx.part_styles);
        if !layers.iter().any(|layer| style_prop(layer.props, "min-height").is_some()) {
            if let Some(height) = style_prop(props, "min-height")
                .and_then(qml_px_or_none)
                .filter(|value| value.parse::<f64>().is_ok_and(|number| number >= 0.0))
            {
                writeln!(out, "{inner}Layout.minimumHeight: {height}").unwrap();
            }
        }
    }
    writeln!(
        out,
        "{inner}property string mosaicDropKey: String({target_key})"
    )
    .unwrap();
    writeln!(out, "{inner}property var mosaicAcceptsKinds: {accepts}").unwrap();
    writeln!(out, "{inner}property bool mosaicDropDisabled: {disabled}").unwrap();
    writeln!(out, "{inner}Accessible.role: Accessible.Grouping").unwrap();
    writeln!(out, "{inner}Accessible.name: mosaicDropKey").unwrap();
    writeln!(
        out,
        "{inner}Accessible.description: mosaicDragScope.announcement"
    )
    .unwrap();
    writeln!(out, "{inner}function mosaicDragEnter(source) {{ {enter} }}").unwrap();
    writeln!(out, "{inner}function mosaicDragLeave(source) {{ {leave} }}").unwrap();
    writeln!(
        out,
        "{inner}function mosaicDropHover(source, position) {{ {hover} }}"
    )
    .unwrap();
    writeln!(
        out,
        "{inner}function mosaicDropAccepted(source, position) {{ {drop_call} }}"
    )
    .unwrap();
    writeln!(out, "{inner}function mosaicPointerPosition(y) {{").unwrap();
    writeln!(out, "{nested}if (height <= 0) return \"into\"").unwrap();
    writeln!(out, "{nested}var ratio = y / height").unwrap();
    writeln!(
        out,
        "{nested}return ratio < (1 / 3) ? \"before\" : (ratio > (2 / 3) ? \"after\" : \"into\")"
    )
    .unwrap();
    writeln!(out, "{inner}}}").unwrap();
    writeln!(
        out,
        "{inner}Component.onCompleted: mosaicDragScope.registerTarget({target_id})"
    )
    .unwrap();
    writeln!(
        out,
        "{inner}Component.onDestruction: mosaicDragScope.unregisterTarget({target_id})"
    )
    .unwrap();
    writeln!(out, "{inner}ColumnLayout {{").unwrap();
    writeln!(out, "{nested}id: {content_id}").unwrap();
    writeln!(out, "{nested}anchors.fill: parent").unwrap();
    // The existing ColumnLayout preserves this narrow authored flex shape.
    // Keep rejected values unread so the degradation report stays honest.
    if let Some(part) = node.part_name.as_deref() {
        let props = part_style_props(node, ctx).unwrap_or(&[]);
        let raw = |name: &str| props.iter().find(|p| p.name == name).map(|p| p.value.trim().trim_matches('"'));
        let layers = collect_state_layers(node, part, ctx.part_styles);
        let static_layout = !layers.iter().any(|layer| layer.props.iter().any(|p|
            matches!(p.name.as_str(), "display" | "flex-direction" | "gap")));
        if raw("min-height").is_some() && raw("display") == Some("flex")
            && raw("flex-direction") == Some("column") && static_layout
        {
            if let Some(gap) = raw("gap").and_then(qml_px_or_none)
                .filter(|v| v.parse::<f64>().is_ok_and(|n| n >= 0.0))
            {
                writeln!(out, "{nested}spacing: {gap}").unwrap();
                for name in ["display", "flex-direction", "gap"] {
                    record_style_read(props, name);
                }
            }
        }
    }
    out.push_str(&emit_qml_children(&node.children, depth + 2, false, ctx)?);
    writeln!(out, "{inner}}}").unwrap();
    writeln!(out, "{inner}DropArea {{").unwrap();
    writeln!(out, "{nested}anchors.fill: parent").unwrap();
    writeln!(out, "{nested}onEntered: function(drag) {{").unwrap();
    writeln!(out, "{nested}    if (!mosaicDragScope.canAccept({target_id}, drag.source)) {{ drag.accepted = false; return }}").unwrap();
    writeln!(out, "{nested}    drag.acceptProposedAction()").unwrap();
    writeln!(out, "{nested}    {target_id}.mosaicDragEnter(drag.source)").unwrap();
    writeln!(out, "{nested}}}").unwrap();
    writeln!(
        out,
        "{nested}onExited: {{ if (drag.source) {target_id}.mosaicDragLeave(drag.source) }}"
    )
    .unwrap();
    writeln!(out, "{nested}onPositionChanged: function(drag) {{").unwrap();
    writeln!(out, "{nested}    if (!mosaicDragScope.canAccept({target_id}, drag.source)) {{ drag.accepted = false; return }}").unwrap();
    writeln!(out, "{nested}    drag.acceptProposedAction()").unwrap();
    writeln!(out, "{nested}    {target_id}.mosaicDropHover(drag.source, {target_id}.mosaicPointerPosition(drag.y))").unwrap();
    writeln!(out, "{nested}}}").unwrap();
    writeln!(out, "{nested}onDropped: function(drop) {{").unwrap();
    writeln!(
        out,
        "{nested}    var position = {target_id}.mosaicPointerPosition(drop.y)"
    )
    .unwrap();
    writeln!(out, "{nested}    if (mosaicDragScope.accept({target_id}, drop.source, position)) drop.accept(Qt.MoveAction)").unwrap();
    writeln!(out, "{nested}    else drop.accepted = false").unwrap();
    writeln!(out, "{nested}}}").unwrap();
    writeln!(out, "{inner}}}").unwrap();
    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

fn qml_drag_text_expr(
    node: &LayoutNode,
    name: &str,
    fallback: &str,
) -> Result<String, PipelineEmitError> {
    let Some(value) = node
        .props
        .iter()
        .find(|prop| prop.name == name)
        .map(|prop| &prop.value)
    else {
        return Ok(fallback.to_string());
    };
    Ok(match value {
        LayoutPropValue::String(value) => format!("\"{}\"", escape_qml_string(value)),
        LayoutPropValue::SlotRef(slot) => {
            let field = to_camel_case_first_lower(slot);
            validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            format!("mosaicRoot.{field}")
        }
        LayoutPropValue::Keyword(value) => format!("\"{}\"", escape_qml_string(value)),
        LayoutPropValue::Expr(expression) => format!("({})", expression.trim()),
        LayoutPropValue::Number(value) => format!("\"{value}\""),
        LayoutPropValue::EmitRef(_) => fallback.to_string(),
    })
}

fn qml_drag_disabled_expr(node: &LayoutNode, specific: &str) -> Result<String, PipelineEmitError> {
    let value = node
        .props
        .iter()
        .find(|prop| prop.name == specific)
        .or_else(|| node.props.iter().find(|prop| prop.name == "disabled"))
        .map(|prop| &prop.value);
    Ok(match value {
        Some(LayoutPropValue::SlotRef(slot)) => {
            let field = to_camel_case_first_lower(slot);
            validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            format!("Boolean(mosaicRoot.{field})")
        }
        Some(LayoutPropValue::Keyword(value)) if value == "true" || value == "false" => {
            value.clone()
        }
        Some(LayoutPropValue::Expr(expression)) => format!("Boolean({})", expression.trim()),
        _ => "false".to_string(),
    })
}

fn qml_drag_accepts_expr(node: &LayoutNode) -> Result<Option<String>, PipelineEmitError> {
    let Some(value) = node
        .props
        .iter()
        .find(|prop| prop.name == "accepts")
        .map(|prop| &prop.value)
    else {
        return Ok(None);
    };
    Ok(Some(match value {
        LayoutPropValue::String(kind) => format!("[\"{}\"]", escape_qml_string(kind)),
        LayoutPropValue::SlotRef(slot) => {
            let field = to_camel_case_first_lower(slot);
            validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            format!("mosaicRoot.{field}")
        }
        LayoutPropValue::Expr(expression) => format!("({})", expression.trim()),
        LayoutPropValue::Keyword(kind) => format!("[\"{}\"]", escape_qml_string(kind)),
        LayoutPropValue::Number(_) | LayoutPropValue::EmitRef(_) => "[]".to_string(),
    }))
}

fn qml_drag_event_call(
    node: &LayoutNode,
    prop: &str,
    ctx: &EmitCtx<'_>,
    values: &[(&str, &str)],
) -> Result<Option<String>, PipelineEmitError> {
    let Some(emit_name) = find_emit_ref_prop(node, prop) else {
        return Ok(None);
    };
    let signal = qml_signal_name(emit_name, ctx.signal_names)?;
    let Some(emit) = ctx.emits.iter().find(|emit| emit.name == emit_name) else {
        return Ok(Some(format!("{signal}()")));
    };
    let args = emit
        .params
        .iter()
        .map(|param| {
            let field = to_camel_case_first_lower(&param.name);
            validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            Ok(values
                .iter()
                .find_map(|(name, value)| (*name == field).then_some(*value))
                .map(str::to_string)
                .unwrap_or_else(|| match &param.r#type {
                    EmitPayloadType::Text | EmitPayloadType::Color => "\"\"".to_string(),
                    EmitPayloadType::Number => "0".to_string(),
                    EmitPayloadType::Bool => "false".to_string(),
                    EmitPayloadType::Component(_) => "null".to_string(),
                }))
        })
        .collect::<Result<Vec<_>, PipelineEmitError>>()?;
    Ok(Some(format!("{signal}({})", args.join(", "))))
}

/// Lower Mosaic's semantic icon vocabulary to Qt Quick Controls.
///
/// The loading glyph uses Qt's native indeterminate `BusyIndicator`. Other
/// semantic names use a `Label` with a compact, cross-font Unicode mapping.
/// Both shapes carry an explicit accessible role and name. Runtime glyphs
/// render both controls in a small wrapper and switch visibility through a
/// property binding, preserving live host updates without rebuilding QML.
fn emit_icon_qml(
    node: &LayoutNode,
    depth: usize,
    ctx: &EmitCtx<'_>,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let nested = "    ".repeat(depth + 2);
    let glyph_value = node
        .props
        .iter()
        .find(|prop| matches!(prop.name.as_str(), "glyph" | "source" | "name"))
        .map(|prop| &prop.value);
    let glyph = qml_icon_text_expression(glyph_value, "star")?;
    let literal_glyph = match glyph_value {
        Some(LayoutPropValue::String(value)) => Some(value.as_str()),
        _ => None,
    };
    let default_name = match literal_glyph {
        Some(value) if value.eq_ignore_ascii_case("spinner") => "\"Loading\"".to_string(),
        Some(value) => format!("\"{}\"", escape_qml_string(value)),
        None => format!(
            "(String({glyph}).trim().toLowerCase() === \"spinner\" ? \"Loading\" : String({glyph}))"
        ),
    };
    let name_value = node
        .props
        .iter()
        .find(|prop| matches!(prop.name.as_str(), "aria-label" | "content-description"))
        .map(|prop| &prop.value);
    let accessible_name = qml_icon_accessible_name(name_value, &default_name)?;
    let style = part_style_props(node, ctx);

    if literal_glyph.is_some_and(|value| value.eq_ignore_ascii_case("spinner")) {
        let mut out = String::new();
        writeln!(out, "{pad}BusyIndicator {{").unwrap();
        writeln!(out, "{inner}running: true").unwrap();
        emit_busy_indicator_style(&mut out, &inner, style);
        writeln!(out, "{inner}Accessible.role: Accessible.ProgressBar").unwrap();
        writeln!(out, "{inner}Accessible.name: {accessible_name}").unwrap();
        writeln!(out, "{pad}}}").unwrap();
        return Ok(out);
    }

    if literal_glyph.is_some() {
        let mut out = String::new();
        writeln!(out, "{pad}Label {{").unwrap();
        writeln!(out, "{inner}text: mosaicRoot.mosaicIconGlyph({glyph})").unwrap();
        if let Some(props) = style {
            for line in qml_text_part_style_lines(props) {
                writeln!(out, "{inner}{line}").unwrap();
            }
        }
        writeln!(out, "{inner}Accessible.role: Accessible.StaticText").unwrap();
        writeln!(out, "{inner}Accessible.name: {accessible_name}").unwrap();
        writeln!(out, "{pad}}}").unwrap();
        return Ok(out);
    }

    let mut out = String::new();
    writeln!(out, "{pad}Item {{").unwrap();
    writeln!(out, "{inner}property string mosaicGlyphName: {glyph}").unwrap();
    writeln!(
        out,
        "{inner}property string mosaicAccessibleName: {accessible_name}"
    )
    .unwrap();
    if let Some(props) = style {
        for line in qml_icon_wrapper_size_lines(props) {
            writeln!(out, "{inner}{line}").unwrap();
        }
    }
    writeln!(out, "{inner}BusyIndicator {{").unwrap();
    writeln!(out, "{nested}anchors.fill: parent").unwrap();
    writeln!(
        out,
        "{nested}visible: parent.mosaicGlyphName.trim().toLowerCase() === \"spinner\""
    )
    .unwrap();
    writeln!(out, "{nested}running: visible").unwrap();
    emit_busy_indicator_style(&mut out, &nested, style);
    writeln!(out, "{nested}Accessible.role: Accessible.ProgressBar").unwrap();
    writeln!(out, "{nested}Accessible.name: parent.mosaicAccessibleName").unwrap();
    writeln!(out, "{inner}}}").unwrap();
    writeln!(out, "{inner}Label {{").unwrap();
    writeln!(out, "{nested}anchors.centerIn: parent").unwrap();
    writeln!(
        out,
        "{nested}visible: parent.mosaicGlyphName.trim().toLowerCase() !== \"spinner\""
    )
    .unwrap();
    writeln!(
        out,
        "{nested}text: mosaicRoot.mosaicIconGlyph(parent.mosaicGlyphName)"
    )
    .unwrap();
    if let Some(props) = style {
        for line in qml_text_part_style_lines(props) {
            writeln!(out, "{nested}{line}").unwrap();
        }
    }
    writeln!(out, "{nested}Accessible.role: Accessible.StaticText").unwrap();
    writeln!(out, "{nested}Accessible.name: parent.mosaicAccessibleName").unwrap();
    writeln!(out, "{inner}}}").unwrap();
    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

fn qml_icon_text_expression(
    value: Option<&LayoutPropValue>,
    fallback: &str,
) -> Result<String, PipelineEmitError> {
    Ok(match value {
        Some(LayoutPropValue::String(value)) => {
            format!("\"{}\"", escape_qml_string(value))
        }
        Some(LayoutPropValue::SlotRef(slot)) => {
            let field = to_camel_case_first_lower(slot);
            validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            field
        }
        Some(LayoutPropValue::Expr(expression)) => expression.trim().to_string(),
        Some(LayoutPropValue::Keyword(value)) => {
            format!("\"{}\"", escape_qml_string(value))
        }
        _ => format!("\"{}\"", escape_qml_string(fallback)),
    })
}

fn qml_icon_accessible_name(
    value: Option<&LayoutPropValue>,
    fallback: &str,
) -> Result<String, PipelineEmitError> {
    Ok(match value {
        Some(LayoutPropValue::String(value)) if value.is_empty() => fallback.to_string(),
        Some(LayoutPropValue::String(value)) => {
            format!("\"{}\"", escape_qml_string(value))
        }
        Some(LayoutPropValue::SlotRef(slot)) => {
            let field = to_camel_case_first_lower(slot);
            validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            format!("({field}.length > 0 ? {field} : {fallback})")
        }
        Some(LayoutPropValue::Expr(expression)) => expression.trim().to_string(),
        Some(LayoutPropValue::Keyword(value)) => {
            format!("\"{}\"", escape_qml_string(value))
        }
        _ => fallback.to_string(),
    })
}

fn qml_icon_wrapper_size_lines(props: &[StyleProp]) -> Vec<String> {
    let Some(size) = style_prop(props, "font-size").and_then(qml_font_pixel_size) else {
        return Vec::new();
    };
    vec![
        format!("implicitWidth: {size}"),
        format!("implicitHeight: {size}"),
        format!("Layout.preferredWidth: {size}"),
        format!("Layout.preferredHeight: {size}"),
    ]
}

fn emit_busy_indicator_style(out: &mut String, pad: &str, props: Option<&[StyleProp]>) {
    let Some(props) = props else { return };
    for line in qml_icon_wrapper_size_lines(props) {
        writeln!(out, "{pad}{line}").unwrap();
    }
    if let Some(color) = style_prop(props, "color").and_then(qml_hex_color_or_none) {
        writeln!(out, "{pad}palette.highlight: \"{color}\"").unwrap();
    }
}

/// Build the `text: ...` attribute for a Text primitive, if a `content`
/// prop is present.
///
/// - `content: "literal"`         → `Some("text: \"literal\"")`.
/// - `content: slot: my-name`     → `Some("text: myName")`.
/// - `content: row-item` (bare)   → `Some("text: rowItem")`, the variable.
/// - No `content` prop            → `None`.
fn build_text_attribute(node: &LayoutNode) -> Option<String> {
    let prop = node.props.iter().find(|p| p.name == "content")?;
    Some(match &prop.value {
        LayoutPropValue::String(s) => format!("text: \"{}\"", escape_qml_string(s)),
        LayoutPropValue::SlotRef(s) => {
            // QML property bindings reference the property by its bare
            // (camelCase) name. `is_safe_identifier` guards against
            // unexpected token shapes.
            let camel = to_camel_case_first_lower(s);
            if is_safe_identifier(&camel) {
                format!("text: {camel}")
            } else {
                "text: \"\"".to_string()
            }
        }
        // A bare NAME is a variable, not a string (UI29 §3.3
        // `name_ref ::= NAME`). In
        //
        //     For ( each: slot: rows, as: row ) { Text ( content: row ) }
        //
        // the Repeater delegate declares `property var row: modelData`,
        // so `text: row` shows each row's value. This arm used to quote
        // the NAME, and every row read the word "row", while React, HTML
        // and XAML showed the value. QML's scope chain gives UI29 §3.4's
        // "For wins": the delegate's property is found before the root's
        // slot property of the same name. Outside a loop the NAME finds
        // the component's own slot property, as React's prop does. An
        // unsafe spelling falls back to empty text, like the slot arm.
        LayoutPropValue::Keyword(k) => {
            let camel = to_camel_case_first_lower(k);
            if is_safe_identifier(&camel) {
                format!("text: {camel}")
            } else {
                "text: \"\"".to_string()
            }
        }
        LayoutPropValue::Number(n) => format!("text: \"{n}\""),
        LayoutPropValue::EmitRef(_) => "text: \"\"".to_string(),
        // U29-G3 expression + UI29 §3.4 scope (PR #4398) — the Expr text
        // is the literal QML expression to evaluate in the surrounding
        // Repeater delegate's scope (where For-loop bindings live as
        // delegate `property var` declarations). mosaic-pkg-grid v0.2.0's
        // `Text ( content: ( v ) )` becomes `text: v` (where `v` is the
        // inner Repeater's `property var v: modelData`); the host gets the
        // live cell text per body cell instead of the empty placeholder
        // this branch used to emit before §3.4 made scope rules explicit.
        LayoutPropValue::Expr(text) => format!("text: {text}"),
    })
}

fn build_text_accessible_name_attribute(node: &LayoutNode) -> Option<String> {
    let prop = node.props.iter().find(|p| p.name == "a11y-label")?;
    match &prop.value {
        LayoutPropValue::String(label) => {
            Some(format!("Accessible.name: \"{}\"", escape_qml_string(label)))
        }
        LayoutPropValue::SlotRef(slot) => {
            let camel = to_camel_case_first_lower(slot);
            is_safe_identifier(&camel).then(|| format!("Accessible.name: {camel}"))
        }
        _ => None,
    }
}

/// Build the `source: ...` attribute for an Image primitive, if a `source`
/// prop is present.
fn build_image_source_attribute(node: &LayoutNode) -> Option<String> {
    let prop = node.props.iter().find(|p| p.name == "source")?;
    Some(match &prop.value {
        LayoutPropValue::String(s) => format!("source: \"{}\"", escape_qml_string(s)),
        LayoutPropValue::SlotRef(s) => {
            let camel = to_camel_case_first_lower(s);
            if is_safe_identifier(&camel) {
                format!("source: {camel}")
            } else {
                "source: \"\"".to_string()
            }
        }
        LayoutPropValue::Keyword(k) => format!("source: \"{k}\""),
        LayoutPropValue::Number(n) => format!("source: \"{n}\""),
        LayoutPropValue::EmitRef(_) => "source: \"\"".to_string(),
        // Same §3.4 unlock as `build_text_attribute` — the Expr text is
        // verbatim QML expression text.
        LayoutPropValue::Expr(text) => format!("source: {text}"),
    })
}

// =====================================================================
// UI29 host primitive emitters
// =====================================================================

/// Inject `anchors.fill: parent` into the first child block of a Stack.
///
/// The walker hands us a child's already-formatted QML block — for
/// example:
///
/// ```text
///         Text {
///             text: "hi"
///         }
/// ```
///
/// For a Z-stack child, we need every top-level block emitted for that
/// logical child to fill the parent overlay, so we insert an
/// `anchors.fill: parent` line directly after each opening `{`. A paired
/// `If`+`Else`, for example, emits two sibling `Loader` blocks. The
/// injection is mechanical text editing on output we produced ourselves
/// — safe by construction. (We always emit the opening brace on its own
/// line, followed by a newline.)
fn inject_anchors_fill_parent(child_qml: &str, depth: usize) -> String {
    inject_qml_child_line(child_qml, depth, "anchors.fill: parent")
}

fn inject_qml_child_line(child_qml: &str, depth: usize, line: &str) -> String {
    let pad = "    ".repeat(depth);
    let inner_pad = "    ".repeat(depth + 1);
    let mut out = String::with_capacity(child_qml.len() + 64);

    for source_line in child_qml.split_inclusive('\n') {
        out.push_str(source_line);

        let opening = source_line.strip_suffix('\n').unwrap_or(source_line);
        let opening = opening.strip_suffix('\r').unwrap_or(opening);
        let Some(content) = opening.strip_prefix(&pad) else {
            continue;
        };

        // Only inject into blocks opened at the logical child's own depth.
        // Nested blocks start with at least one more indentation level.
        if !content.starts_with(' ') && content.ends_with('{') {
            out.push_str(&inner_pad);
            out.push_str(line);
            out.push('\n');
        }
    }

    out
}

/// Pick the QML argument list for invoking the named signal.
///
/// QML signals are arity-strict: passing the wrong number of args
/// is a runtime error at the call site, not a silent ignore.  When
/// the .mil declares `emit onFormulaChange ( value : text )`, the
/// QML signal is declared `signal formulaChange(string value)` and
/// must be invoked as `formulaChange(text)`.  When the .mil declares
/// `emit onCommit ;` (no payload), the QML signal is `signal commit()`
/// and must be invoked as `commit()`.
///
/// Returns `""` for zero-arity signals, `"text"` for any signal with
/// one or more declared params (the conventional payload for
/// `HostInput`-style sources — the contents of the text field).
///
/// If the signal name isn't found in `emits` (defensive — should not
/// happen for well-formed input), falls back to `""` so QML at least
/// won't error on extra args.
fn pick_signal_arg(emit_name: &str, emits: &[EmitDecl]) -> &'static str {
    pick_signal_arg_with(emit_name, emits, "text")
}

/// Generic variant: pick the QML invocation argument list, supplying
/// a custom payload token to use when the signal declares ≥1 params.
///
/// Used by emitters where the natural payload is something other
/// than `text` — e.g. `checked` for `Checkbox.toggled(bool)`, or
/// `value` for a custom numeric control.  Returns `""` for the
/// parameterless case so a zero-arity signal is invoked with no
/// args (the bug that prompted this helper in the first place).
fn pick_signal_arg_with(
    emit_name: &str,
    emits: &[EmitDecl],
    payload_token: &'static str,
) -> &'static str {
    let arity = emits
        .iter()
        .find(|e| e.name == emit_name)
        .map(|e| e.params.len())
        .unwrap_or(0);
    if arity == 0 {
        ""
    } else {
        payload_token
    }
}

/// Lower a `HostInput` node to a QML `TextInput { ... }` block.
///
/// ## Property handling
///
/// | moslayout prop          | QML output                                                  |
/// |---|---|
/// | `value: slot: x`        | `text: x` (bare identifier — QML binds to the property)     |
/// | `value: "literal"`      | `text: "literal"` (escaped)                                 |
/// | `read-only: slot: x`    | `readOnly: x`                                               |
/// | `read-only: true/false` | `readOnly: true/false`                                      |
/// | `placeholder: "..."`    | `TextField { placeholderText: "..." }`                     |
/// | `placeholder: slot: x`  | `TextField { placeholderText: x }`                         |
/// | `onChange: emit: onE`   | `onTextChanged: e(<arg>)`  — `arg` is `text` when the signal      |
/// |                         | declares one parameter, empty when it declares zero (see          |
/// |                         | `pick_signal_arg`).                                               |
/// | `onCommit: emit: onE`   | `onAccepted: e(<arg>)` — fires on Enter, same arg rule;           |
/// |                         | a `TextArea` uses `Keys.onPressed` for Ctrl/Cmd+Enter instead     |
/// | `onCancel: emit: onE`   | `Keys.onEscapePressed: function(event) { e(<arg>); event.accepted = true }` |
///
/// ## Signal arity matters
///
/// QML enforces signal arity strictly — invoking a parameterless
/// `signal commit()` with `commit(text)` errors with
/// "too many arguments", and a `signal formulaChange(string value)`
/// invoked as `formulaChange()` errors with "Insufficient arguments".
/// The emitter therefore checks the interface's `EmitDecl` for the
/// referenced signal and inserts `text` only when the signal has
/// exactly one declared parameter (the conventional shape — a single
/// payload value: the new text).  Zero-param signals are invoked with
/// no args; multi-param signals are also invoked with `text` for the
/// first slot (callers can wire the rest), which is the v0.1.0
/// compromise — full multi-arg lowering is a follow-up.
///
/// The Enter / Escape mapping mirrors UI25 §10 (the React backend
/// merges both into a single `onKeyDown` handler; QML has dedicated
/// signal handlers for both, so we use them directly).
///
/// `multiline: true` (UI29 §2.1) selects Qt Quick Controls' native
/// `TextArea`, exactly as it does for the legacy `Input`. This path used to
/// pass a hard-wired `false`, so every multiline `HostInput` was drawn as a
/// one-line field (#15930).
fn emit_host_input_qml(
    node: &LayoutNode,
    depth: usize,
    ctx: &EmitCtx,
) -> Result<String, PipelineEmitError> {
    let multiline = find_keyword_prop(node, "multiline") == Some("true");
    emit_text_input_qml(node, depth, ctx, multiline)
}

/// Lower the still-supported UI25 `Input` primitive: the single-line form
/// shares the host-input path, and `multiline: true` uses Qt Quick
/// Controls' native `TextArea`, as `HostInput` now does too (#15930).
fn emit_legacy_input_qml(
    node: &LayoutNode,
    depth: usize,
    ctx: &EmitCtx,
) -> Result<String, PipelineEmitError> {
    let multiline = find_keyword_prop(node, "multiline") == Some("true");
    emit_text_input_qml(node, depth, ctx, multiline)
}

/// Shared lowering for Qt's single-line and multiline text controls.
fn emit_text_input_qml(
    node: &LayoutNode,
    depth: usize,
    ctx: &EmitCtx,
    multiline: bool,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner_pad = "    ".repeat(depth + 1);
    let mut out = String::new();
    let typography = typography_lines(node, ctx);
    let placeholder_line = build_placeholder_text_attribute(node)?;
    let control_tag = if multiline {
        "TextArea"
    } else if placeholder_line.is_some() {
        "TextField"
    } else {
        "TextInput"
    };
    writeln!(out, "{pad}{control_tag} {{").unwrap();

    // Authored part styles. Without this the control read none at all, so
    // padding, background and opacity were dropped on Qt while every other
    // backend applied them (#14780).
    //
    // #15155 -- THREE sources write into this one object: the authored
    // part style, the live typography binding, and the enclosing cell's
    // text style. A QML object may assign a property once, and a second
    // assignment is a hard `qmlcachegen` error that fails the whole app's
    // build. `qml_property_owners` settles ownership once, highest
    // precedence first, so each property is written by exactly one source.
    //
    // Precedence, and why: a live typography binding is the most specific
    // thing anyone can express, so it outranks both (this is the rule the
    // old hand-rolled `font.pixelSize` filter encoded). An authored part
    // style outranks the cell style it sits inside, the ordinary
    // specific-beats-inherited answer.
    let part_lines = host_control_style_qml_lines(node, ctx, QmlControlStyle::TEXT_ENTRY);
    let cell_lines = ctx
        .text_style
        .as_ref()
        .map(cell_text_style_lines)
        .unwrap_or_default();
    let deduped = qml_dedupe_sources(&[&typography, &part_lines, &cell_lines]);

    for line in &deduped[1] {
        writeln!(out, "{inner_pad}{line}").unwrap();
    }
    for line in &deduped[0] {
        writeln!(out, "{inner_pad}{line}").unwrap();
    }

    if let Some(part) = node.part_name.as_deref() {
        writeln!(
            out,
            "{inner_pad}objectName: \"{}\"",
            escape_qml_string(part)
        )
        .unwrap();
    }

    // When the input is a styled cell's editor (it sits inside a styled
    // `Box [cell]` whose text style is in scope), fill the cell and adopt
    // its alignment / colour / font so the in-place editor matches the
    // surrounding cells. `TextInput` honours the same `Text.Align*`
    // enums and `font.*` / `color` properties as `Text`.
    for line in &deduped[2] {
        writeln!(out, "{inner_pad}{line}").unwrap();
    }

    // text: <slot or literal>
    if let Some(line) = build_value_attribute(node) {
        writeln!(out, "{inner_pad}{line}").unwrap();
    }

    // readOnly: <slot or literal>
    if let Some(line) = build_read_only_attribute(node) {
        writeln!(out, "{inner_pad}{line}").unwrap();
    }

    // UI58 — a DIFFERENT affordance from `read-only`: a read-only field takes
    // keyboard focus and announces as editable-but-read-only; a disabled one
    // is skipped by focus and announces as unavailable (#14772).
    //
    // QML spells it `enabled`, so the slot is negated -- the same polarity
    // flip HostButton already uses.
    if let Some(slot) = find_slot_ref_prop(node, "disabled") {
        let camel = to_camel_case_first_lower(slot);
        if is_safe_identifier(&camel) {
            writeln!(out, "{inner_pad}enabled: !{camel}").unwrap();
        }
    } else if find_keyword_prop(node, "disabled") == Some("true") {
        writeln!(out, "{inner_pad}enabled: false").unwrap();
    }

    let named = match node
        .props
        .iter()
        .find(|prop| prop.name == "a11y-label")
        .map(|prop| &prop.value)
    {
        Some(LayoutPropValue::String(label)) => {
            writeln!(
                out,
                "{inner_pad}Accessible.name: \"{}\"",
                escape_qml_string(label)
            )
            .unwrap();
            true
        }
        Some(LayoutPropValue::SlotRef(slot)) => {
            let camel = to_camel_case_first_lower(slot);
            validate_safe_identifier(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
            writeln!(out, "{inner_pad}Accessible.name: {camel}").unwrap();
            true
        }
        Some(LayoutPropValue::Expr(expr)) => {
            writeln!(out, "{inner_pad}Accessible.name: {expr}").unwrap();
            true
        }
        _ => false,
    };

    if find_keyword_prop(node, "auto-focus") == Some("true") {
        writeln!(out, "{inner_pad}Component.onCompleted: forceActiveFocus()").unwrap();
    }

    // Qt exposes TextArea's native editable-text role. Use its placeholder as
    // the default accessible name too, matching SwiftUI's legacy Input lowering
    // and ensuring the unlabeled legacy primitive is still announced usefully.
    //
    // Only as a *default*: an authored `a11y-label` already wrote
    // `Accessible.name` above, and a second assignment to the same property
    // is a hard `qmlcachegen` error — a multiline input with both a label and
    // a placeholder failed the build (J3b-pre, #14416).
    if multiline && !named {
        if let Some(value) = placeholder_line
            .as_deref()
            .and_then(|line| line.strip_prefix("placeholderText: "))
        {
            writeln!(out, "{inner_pad}Accessible.name: {value}").unwrap();
        }
    }

    // placeholderText is available on TextField and TextArea.
    if let Some(line) = placeholder_line {
        writeln!(out, "{inner_pad}{line}").unwrap();
    }

    // onTextChanged: e(<arg>)
    if let Some(emit_name) = find_emit_ref_prop(node, "onChange") {
        let camel = qml_signal_name(emit_name, ctx.signal_names)?;
        let arg = pick_signal_arg(emit_name, ctx.emits);
        writeln!(out, "{inner_pad}onTextChanged: {camel}({arg})").unwrap();
    }

    // The single-line controls commit on Enter through `accepted`.
    //
    // TextArea has no `accepted` signal: Enter inserts a newline. Its commit
    // key is UI25 §4's Ctrl+Enter (Windows, Linux) or Cmd+Enter (macOS),
    // caught in `Keys.onPressed`, which runs before TextArea's own key
    // handling, so accepting the event keeps the chord out of the text.
    //
    // Qt swaps the modifier names on macOS: Cmd arrives as ControlModifier
    // and the physical Control key as MetaModifier. Testing both is what
    // makes one handler mean "Ctrl+Enter here, Cmd+Enter on a Mac".
    // `Key_Enter` is the keypad Enter; `Key_Return` the main one.
    //
    // `Keys.onEscapePressed` (onCancel, below) is a key-specific handler, so
    // Qt runs it before `onPressed`; the two never compete for a key.
    if let Some(emit_name) = find_emit_ref_prop(node, "onCommit") {
        let camel = qml_signal_name(emit_name, ctx.signal_names)?;
        let arg = pick_signal_arg(emit_name, ctx.emits);
        if multiline {
            writeln!(
                out,
                "{inner_pad}Keys.onPressed: function(event) {{ if ((event.key === Qt.Key_Return || event.key === Qt.Key_Enter) && (event.modifiers & (Qt.ControlModifier | Qt.MetaModifier))) {{ {camel}({arg}); event.accepted = true }} }}"
            )
            .unwrap();
        } else {
            writeln!(out, "{inner_pad}onAccepted: {camel}({arg})").unwrap();
        }
    }

    // Keys.onEscapePressed: function(event) { e(<arg>); event.accepted = true }
    //
    // `event` is a declared parameter, not an injected one: Qt 6 deprecates
    // signal-parameter injection into handler blocks and warns at run time.
    if let Some(emit_name) = find_emit_ref_prop(node, "onCancel") {
        let camel = qml_signal_name(emit_name, ctx.signal_names)?;
        let arg = pick_signal_arg(emit_name, ctx.emits);
        writeln!(
            out,
            "{inner_pad}Keys.onEscapePressed: function(event) {{ {camel}({arg}); event.accepted = true }}"
        )
        .unwrap();
    }

    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

/// Which of a control's QML properties an authored part style can reach.
///
/// Qt Quick Controls do not share one surface: a `CheckBox` has no
/// `palette.buttonText`, a `Slider` renders no text at all, and a `Slider`'s
/// `background` is its GROOVE rather than a plain surface behind it, so
/// replacing that with a filled rectangle would delete the control's own
/// visual instead of decorating it.
///
/// Padding and opacity are `Control`/`Item` properties and apply to every one.
#[derive(Debug, Clone, Copy)]
struct QmlControlStyle {
    /// The QML property carrying the control's text colour, when it has text.
    text_color: Option<&'static str>,
    /// Whether `font.*` applies.
    font: bool,
    /// Whether `background:` is a plain surface this may replace.
    background: bool,
}

impl QmlControlStyle {
    const BUTTON: Self = Self {
        text_color: Some("palette.buttonText"),
        font: true,
        background: true,
    };
    /// `CheckBox` and `RadioButton` label through `palette.windowText`.
    const CHECKABLE: Self = Self {
        text_color: Some("palette.windowText"),
        font: true,
        background: true,
    };
    /// `TextField` and `SpinBox` expose the editor colour as `color`.
    const TEXT_ENTRY: Self = Self {
        text_color: Some("color"),
        font: true,
        background: true,
    };
    /// A `Slider` has no text, and its `background` is the groove.
    const SLIDER: Self = Self {
        text_color: None,
        font: false,
        background: false,
    };
}

/// Lower a styled Mosaic control part into QML property lines.
///
/// Previously this was button-only, and five other host primitives read no
/// part styles at all -- so authored padding, background and opacity were
/// silently dropped on every checkbox, radio, text input, slider and number
/// input, on Qt alone (#14780). React, SwiftUI and XAML all style them.
/// The QML property a generated line assigns, when it assigns one at the
/// object's TOP level.
///
/// Returns `None` for a nested line (any leading whitespace -- the emitter
/// indents children of a `background: Rectangle {` block), and for
/// anything that is not a plain `name:` assignment, notably
/// `Binding on font.pixelSize { ... }`, whose text contains a colon but
/// binds no property of its own here.
fn qml_top_level_property(line: &str) -> Option<&str> {
    if line.starts_with(char::is_whitespace) {
        return None;
    }
    let name = line.split_once(':')?.0;
    let ok = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
        && name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
    ok.then_some(name)
}

/// The net block nesting a generated line opens, counting ONLY braces that
/// are QML syntax -- never one inside a string literal.
///
/// A raw `matches('{').count()` is wrong here, and reachably so. State
/// conditions are interpolated verbatim into generated lines by
/// `conditional_color_expr` (`( {condition} ) ? "{value}" : ...`), and an
/// authored condition may compare against a string: `mode == "{"` emits
///
/// ```text
/// color: ( mode == "{" ) ? "#ff0000" : "#000000"
/// ```
///
/// A raw count reads that as opening a block. If the line is then dropped
/// by [`qml_dedupe_sources`], the skip never finds its close and swallows
/// every remaining line -- `font.family` and `font.pixelSize` silently
/// vanish from the control. The same desync can strand a real `}` and
/// close the enclosing object early.
///
/// `moslayout-compiler`'s `token_source_text` re-quotes strings precisely
/// so their contents cannot contribute structural characters to emitted
/// source. This is the consumer that has to honour that invariant.
fn qml_brace_delta(line: &str) -> i32 {
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for ch in line.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_string => escaped = true,
            '"' => in_string = !in_string,
            '{' if !in_string => depth += 1,
            '}' if !in_string => depth -= 1,
            _ => {}
        }
    }
    depth
}

/// Partition generated property lines so each QML property is assigned by
/// exactly ONE source.
///
/// #15155 -- a QML object may assign a property once. "Property value set
/// multiple times" is a hard `qmlcachegen` error, not a warning, so two
/// writers landing on one object take the whole app's build down. That is
/// what happened when a part authored `color`: the part style and the
/// enclosing cell's text style both wrote `color:` onto one `TextInput`,
/// and the Trestle build failed three packages downstream of the authored
/// value.
///
/// `sources` is given HIGHEST PRECEDENCE FIRST, and the returned vectors
/// come back IN THE SAME ORDER, filtered. Callers emit each in its own
/// position, so the generated file's shape is unchanged apart from the
/// duplicates that could never have compiled.
///
/// Returning the filtered sources -- rather than an ownership map the
/// caller indexes with a hand-written number -- is deliberate: the index
/// and the precedence array cannot drift apart if there is only one call
/// and the result carries its own order.
///
/// This replaces a one-property special case. The three emission sites
/// each filtered `font.pixelSize:` by hand when a live typography binding
/// replaced it, which guarded the single overlap someone had hit and left
/// `color` -- and every future overlap -- open.
///
/// When a dropped line OPENS a block (`background: Rectangle {`), its
/// children are dropped with it; otherwise they would be re-parented onto
/// the control, or its `}` left stranded.
fn qml_dedupe_sources(sources: &[&[String]]) -> Vec<Vec<String>> {
    let mut owner: HashMap<&str, usize> = HashMap::new();
    for (idx, source) in sources.iter().enumerate() {
        for line in source.iter() {
            if let Some(property) = qml_top_level_property(line) {
                owner.entry(property).or_insert(idx);
            }
        }
    }

    sources
        .iter()
        .enumerate()
        .map(|(idx, source)| {
            let mut kept = Vec::new();
            let mut skip_depth: i32 = 0;
            for line in source.iter() {
                if skip_depth > 0 {
                    skip_depth += qml_brace_delta(line);
                    continue;
                }
                let drop = qml_top_level_property(line)
                    .and_then(|p| owner.get(p))
                    .is_some_and(|o| *o != idx);
                if drop {
                    skip_depth = qml_brace_delta(line);
                    continue;
                }
                kept.push(line.clone());
            }
            kept
        })
        .collect()
}

fn host_control_style_qml_lines(
    node: &LayoutNode,
    ctx: &EmitCtx,
    caps: QmlControlStyle,
) -> Vec<String> {
    let Some(part) = node.part_name.as_deref() else {
        return Vec::new();
    };
    let base = ctx.part_styles.get(part).map(Vec::as_slice).unwrap_or(&[]);
    let state_layers = collect_state_layers(node, part, ctx.part_styles);
    if base.is_empty() && state_layers.is_empty() {
        return Vec::new();
    }

    let mut lines = Vec::new();
    // Host controls participate in Qt Quick Layouts directly, so authored
    // scalar geometry belongs on the control just as it does on a styled box.
    // Keep the implicit size and the layout hint in sync; either property on
    // its own is insufficient when the same control is emitted inside and
    // outside a Layout. Percentages and intrinsic CSS keywords remain
    // deliberate degradations because `qml_px_or_none` rejects them.
    if host_control_has_fill_width(base, &state_layers) {
        lines.push("Layout.fillWidth: true".to_string());
    } else {
        let width = conditional_lowered_px_expr(base, &state_layers, "width", "0");
        if let Some(width) = width {
            lines.push(format!("implicitWidth: {width}"));
            lines.push(format!("Layout.preferredWidth: {width}"));
        }
        // Preferred sizing alone permits the layout to shrink an editor.
        // Keep the same narrow, validated bridge used by containers and text;
        // fill geometry and general flex semantics remain outside its scope.
        if let Some(minimum) = static_delegate_min_width(base, &state_layers) {
            lines.push(format!("Layout.minimumWidth: {minimum}"));
        }
    }
    let height = conditional_lowered_px_expr(base, &state_layers, "height", "0");
    if let Some(height) = height {
        lines.push(format!("implicitHeight: {height}"));
        lines.push(format!("Layout.preferredHeight: {height}"));
    }
    // #16223 -- Controls expose one property per edge. Reuse the container
    // resolver so longhands override the shorthand with the same CSS rules.
    for (edge, property) in [
        ("padding-left", "leftPadding"),
        ("padding-right", "rightPadding"),
        ("padding-top", "topPadding"),
        ("padding-bottom", "bottomPadding"),
    ] {
        if let Some(value) = conditional_padding_edge_expr(base, &state_layers, edge) {
            lines.push(format!("{property}: {value}"));
        }
    }
    if let Some(property) = caps.text_color {
        let foreground = style_prop(base, "color").and_then(qml_hex_color_or_none);
        if let Some(foreground) =
            conditional_color_expr(foreground, &state_layers, &["color"], "black")
        {
            lines.push(format!("{property}: {foreground}"));
        }
    }
    if caps.font {
        let font_family = style_prop(base, "font-family").and_then(qml_font_family_literal);
        if let Some(font_family) = conditional_scalar_expr(
            font_family,
            &state_layers,
            "font-family",
            "Qt.application.font.family",
            qml_font_family_literal,
        ) {
            lines.push(format!("font.family: {font_family}"));
        }
        let font_size = style_prop(base, "font-size").and_then(qml_font_pixel_size);
        if let Some(font_size) = conditional_scalar_expr(
            font_size,
            &state_layers,
            "font-size",
            "Qt.application.font.pixelSize",
            qml_font_pixel_size,
        ) {
            lines.push(format!("font.pixelSize: {font_size}"));
        }
        if let Some(is_bold) = style_prop(base, "font-weight").and_then(qml_font_weight_is_bold) {
            lines.push(format!("font.bold: {is_bold}"));
        }
        if let Some(spacing) = qml_letter_spacing(base) {
            lines.push(format!("font.letterSpacing: {spacing}"));
        }
    }
    // `opacity` on the CONTROL, not on its background Rectangle: it is an Item
    // property, so putting it here composites the control, its text and its
    // background together. On the Rectangle it would fade the fill and leave
    // the label at full strength.
    //
    // #14741 added opacity to Qt's three Rectangle paint builders, and host
    // controls are a fourth path none of them reach -- so a `Box` part honoured
    // an authored opacity while a `HostButton` part silently ignored it on the
    // same backend (#14775).
    let base_opacity = style_prop(base, "opacity").and_then(qml_number_or_none);
    if let Some(opacity) = conditional_number_expr(base_opacity, &state_layers, "opacity", "1") {
        lines.push(format!("opacity: {opacity}"));
    }

    let base_background = style_prop(base, "background")
        .or_else(|| style_prop(base, "background-color"))
        .and_then(qml_hex_color_or_none);
    let background = conditional_color_expr(
        base_background,
        &state_layers,
        &["background", "background-color"],
        "transparent",
    );
    let base_border_color = style_prop(base, "border-color").and_then(qml_hex_color_or_none);
    let border_color = conditional_color_expr(
        base_border_color,
        &state_layers,
        &["border-color"],
        "transparent",
    );
    // Conditional for the same reason `border_color` above already is. This
    // is the FOURTH place Qt assembles a Rectangle's paint properties, and
    // wiring a property into three of them is how this emitter has silently
    // dropped things before -- see the note on `opacity` in the styled-box
    // builder. Button and Input author `border-radius` per size variant, and
    // read from the base alone every size rendered with the base's corner.
    let border_width = conditional_px_expr(
        style_prop(base, "border-width").and_then(qml_px_or_none),
        &state_layers,
        "border-width",
        "0",
    );
    let radius = conditional_px_expr(
        style_prop(base, "border-radius").and_then(qml_px_or_none),
        &state_layers,
        "border-radius",
        "0",
    );
    if caps.background
        && (background.is_some()
            || border_color.is_some()
            || border_width.is_some()
            || radius.is_some())
    {
        lines.push("background: Rectangle {".to_string());
        if let Some(background) = background {
            lines.push(format!("    color: {background}"));
        } else {
            lines.push("    color: \"transparent\"".to_string());
        }
        if let Some(radius) = radius {
            lines.push(format!("    radius: {radius}"));
        }
        if let Some(border_color) = border_color {
            lines.push(format!("    border.color: {border_color}"));
        }
        if let Some(border_width) = border_width {
            lines.push(format!("    border.width: {border_width}"));
        }
        lines.push("}".to_string());
    }

    lines
}

/// Lower a `HostButton` node to a QML `Button { ... }` block.
///
/// `Button` lives in `QtQuick.Controls`, which we import only when
/// the layout tree references a primitive that needs it (see
/// `tree_needs_controls_import`).
///
/// ## Property handling
///
/// | moslayout prop          | QML output                                |
/// |---|---|
/// | `label: slot: x`        | `text: x` (bare identifier)               |
/// | `label: "literal"`      | `text: "literal"` (escaped)               |
/// | `disabled: slot: x`     | `enabled: !x`                             |
/// | `disabled: true/false`  | `enabled: !true` / `enabled: !false`      |
/// | `onTap: emit: onE`      | `onClicked: e()`                          |
fn emit_host_button_qml(
    node: &LayoutNode,
    depth: usize,
    ctx: &EmitCtx,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner_pad = "    ".repeat(depth + 1);
    // UI41, #12028 item 1 — shadow the `Button` element itself (not its
    // nested `background: Rectangle { ... }`, which is a property VALUE
    // position, not a place a sibling `MultiEffect` can attach to).
    // Base props only (see `part_elevation_tier`'s doc comment).
    let elevation = node
        .part_name
        .as_deref()
        .and_then(|part| ctx.part_styles.get(part))
        .and_then(|base| part_elevation_tier(base));
    let elevation_id = elevation.is_some().then(|| next_elevation_id(ctx));
    let mut out = String::new();
    let typography = typography_lines(node, ctx);
    writeln!(out, "{pad}Button {{").unwrap();
    if let Some(id) = &elevation_id {
        writeln!(out, "{inner_pad}id: {id}").unwrap();
    }

    if let Some(part) = node.part_name.as_deref() {
        writeln!(
            out,
            "{inner_pad}objectName: \"{}\"",
            escape_qml_string(part)
        )
        .unwrap();
    }

    // text: <slot or literal> — sourced from the `label` prop.
    if let Some(line) = build_label_attribute(node) {
        writeln!(out, "{inner_pad}{line}").unwrap();
    }
    // …drawn as plain text when it is application data.
    for line in plain_label_content_item(node, PlainLabelKind::Button).unwrap_or_default() {
        writeln!(out, "{inner_pad}{line}").unwrap();
    }

    // Keep the authored accessible name independent from the compact visual
    // label. TaskApp uses an expression here so each repeated completion
    // button announces the action and task name instead of only "○" / "✓".
    //
    // Setting `Accessible.name` replaces the Controls default binding
    // (`name` follows `text`), so a run-time name that turns out empty would
    // leave the button unnamed. Dynamic names fall back to the button's own
    // `text` with `||`, and a literal "" is not written at all (#15427).
    match node
        .props
        .iter()
        .find(|prop| prop.name == "a11y-label")
        .map(|prop| &prop.value)
    {
        Some(LayoutPropValue::String(label)) if label.is_empty() => {}
        Some(LayoutPropValue::String(label)) => {
            writeln!(
                out,
                "{inner_pad}Accessible.name: \"{}\"",
                escape_qml_string(label)
            )
            .unwrap();
        }
        Some(LayoutPropValue::SlotRef(name)) | Some(LayoutPropValue::Keyword(name)) => {
            let camel = to_camel_case_first_lower(name);
            validate_safe_identifier(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
            writeln!(out, "{inner_pad}Accessible.name: ({camel}) || text").unwrap();
        }
        Some(LayoutPropValue::Expr(expr)) => {
            writeln!(out, "{inner_pad}Accessible.name: ({}) || text", expr.trim()).unwrap();
        }
        _ => {}
    }

    // UI86: the application-owned selected state, on the Accessible attached
    // object only. The Button's own `checkable` stays false, so a click never
    // toggles anything (and the role stays Button, not CheckBox); the host
    // decides, and the next props say so.
    //
    // Qt Quick Controls fights this once. When accessibility becomes active,
    // `QQuickAbstractButton::accessibilityActiveChanged` writes the Button's
    // own `checked` and `checkable` (both false here) onto this attached
    // object, from C++. Nothing re-evaluates a constant, so `checkable: true`
    // would be lost for good, and `checked` would be wrong until the selection
    // next changed.
    //
    // So the state lives in a property of its own, `mosaicSelected`, and the
    // attached values are *pushed* from it: on every selection change, and
    // whenever something else overwrites them. That holds whether or not an
    // overwrite removes the `Accessible.checked` binding, so the lowering does
    // not depend on the difference between a C++ write and a QML one.
    if let Some(selected) = host_button_selected_qml(node)? {
        for line in [
            format!("property bool mosaicSelected: {selected}"),
            "Accessible.checkable: true".to_string(),
            "Accessible.checked: mosaicSelected".to_string(),
            "onMosaicSelectedChanged: Accessible.checked = mosaicSelected".to_string(),
            "Accessible.onCheckableChanged: if (!Accessible.checkable) Accessible.checkable = true"
                .to_string(),
            "Accessible.onCheckedChanged: if (Accessible.checked !== mosaicSelected) Accessible.checked = mosaicSelected"
                .to_string(),
        ] {
            writeln!(out, "{inner_pad}{line}").unwrap();
        }
    }

    // enabled: !<slot or literal> — inverted from `disabled`.
    if let Some(line) = build_disabled_to_enabled_attribute(node) {
        writeln!(out, "{inner_pad}{line}").unwrap();
    }

    // #15155 -- see `qml_property_owners`: one writer per property.
    let button_part_lines = host_control_style_qml_lines(node, ctx, QmlControlStyle::BUTTON);
    let button_deduped = qml_dedupe_sources(&[&typography, &button_part_lines]);
    for line in &button_deduped[1] {
        writeln!(out, "{inner_pad}{line}").unwrap();
    }
    for line in &button_deduped[0] {
        writeln!(out, "{inner_pad}{line}").unwrap();
    }

    // onClicked: e(<arg>) — buttons fire QML's `clicked()` signal
    // which carries no payload.  If the author declared `emit onTap
    // ;` (parameterless) we emit `e()`; if they declared a payload
    // (rare but allowed) we still emit `e()` because the button has
    // nothing to pass — surface the gap as a comment so the
    // mismatch is visible to the author.  `pick_signal_arg` returns
    // `""` for arity-0 signals which is what we want; for arity-≥1
    // it returns `"text"`, but a button has no `text` in scope, so
    // we explicitly take the empty-arg path here.
    if let Some(emit_name) =
        find_emit_ref_prop(node, "onClick").or_else(|| find_emit_ref_prop(node, "onTap"))
    {
        let camel = qml_signal_name(emit_name, ctx.signal_names)?;
        if let Some(args) = host_button_signal_args(emit_name, ctx) {
            writeln!(out, "{inner_pad}onClicked: {camel}({args})").unwrap();
        } else {
            let arity = ctx
                .emits
                .iter()
                .find(|e| e.name == *emit_name)
                .map(|e| e.params.len())
                .unwrap_or(0);
            writeln!(
                out,
                "{inner_pad}// NOTE: signal '{emit_name}' declares {arity} param(s) but Qt's Button.clicked() has no supported row payload; invoking parameterless"
            )
            .unwrap();
            writeln!(out, "{inner_pad}onClicked: {camel}()").unwrap();
        }
    }

    writeln!(out, "{pad}}}").unwrap();
    if let Some(id) = &elevation_id {
        out = qml_elevation_wrap(out, elevation, id, &pad);
    }
    Ok(out)
}

fn host_button_signal_args(emit_name: &str, ctx: &EmitCtx) -> Option<String> {
    let Some(emit) = ctx.emits.iter().find(|e| e.name == emit_name) else {
        return Some(String::new());
    };
    if emit.params.is_empty() {
        return Some(String::new());
    }
    if emit.params.len() != 1 {
        return None;
    }
    match &emit.params[0].r#type {
        EmitPayloadType::Text | EmitPayloadType::Color | EmitPayloadType::Component(_) => {
            ctx.enclosing_item.clone()
        }
        EmitPayloadType::Number => ctx.enclosing_index.clone(),
        EmitPayloadType::Bool => None,
    }
}

/// Lower a `HostDialog` node (UI29-1, the 16th kernel primitive) to a
/// QML `Popup { ... }` block.
///
/// `Popup` lives in `QtQuick.Controls`. With `modal: true` it
/// installs a focus trap and a backdrop dim automatically; with
/// `modal: false` it behaves as an in-flow popover.
///
/// ## Property handling
///
/// | moslayout prop                         | QML output                                                              |
/// |---|---|
/// | `open: slot: x`                        | `visible: x` (bare identifier binding)                                  |
/// | `open: true/false`                     | `visible: true/false`                                                   |
/// | `modal: true` (keyword)                | `modal: true`                                                           |
/// | `modal: false` (keyword)               | `modal: false`                                                          |
/// | `title: slot: x`                       | a `Text { text: x; font.bold: true }` as the first contentItem child   |
/// | `title: "literal"`                     | a `Text { text: "literal"; font.bold: true }` as the first child       |
/// | `dismiss-on-backdrop: false` (kw)      | `closePolicy: Popup.CloseOnEscape`                                      |
/// | `dismiss-on-backdrop: true` (kw)       | `closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutsideParent`    |
/// | (no `dismiss-on-backdrop`)             | same as `true` — the default                                            |
/// | `onClose: emit: onE`                   | `onClosed: e()` — Popup's signal name is past-tense `closed`            |
/// | `onOpen: emit: onE`                    | `onOpened: e()` — past-tense `opened` to match Qt convention            |
///
/// ## Why `contentItem: ColumnLayout`
///
/// `Popup` accepts a single `contentItem` element that hosts the
/// dialog's body. We always wrap children in a `ColumnLayout` so
/// authors can drop in any number of children without thinking about
/// `Popup`'s single-element constraint. The children walk through
/// `emit_qml_children` so nested `If`/`Else`/`For` inside the dialog
/// body work without special-casing.
///
/// ## Title: no native `Popup.title`
///
/// Plain `Popup` has no built-in title slot (QtQuick.Controls's
/// `Dialog` subclass does, but it brings in extra footer/header
/// machinery we don't want for a primitive). When a `title:` prop is
/// bound, we synthesise a bold `Text` element as the first child of
/// `contentItem`, before the author's children.
fn emit_host_dialog_qml(
    node: &LayoutNode,
    depth: usize,
    ctx: &EmitCtx,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner_pad = "    ".repeat(depth + 1);
    let content_pad = "    ".repeat(depth + 2);
    let mut out = String::new();
    writeln!(out, "{pad}Popup {{").unwrap();

    // modal: <bool>. Defaults to `true` when the prop is absent, per
    // UI29-1 §2.1. The grammar passes the boolean literal through as a
    // `Keyword("true"|"false")` value.
    let modal_keyword = find_keyword_prop(node, "modal").unwrap_or("true");
    let modal_value = if matches!(modal_keyword, "true" | "false") {
        modal_keyword
    } else {
        "true"
    };
    writeln!(out, "{inner_pad}modal: {modal_value}").unwrap();

    // visible: <slot or literal>. Sourced from `open`. When absent the
    // dialog stays hidden until something binds visibility — emit
    // `visible: false` so the QML is well-formed and predictable.
    if let Some(line) = build_open_attribute(node) {
        writeln!(out, "{inner_pad}{line}").unwrap();
    } else {
        writeln!(out, "{inner_pad}visible: false").unwrap();
    }

    // closePolicy: chosen by `dismiss-on-backdrop`. The default
    // (absent or explicit `true`) accepts both Esc and outside-press;
    // `dismiss-on-backdrop: false` keeps only Esc so the dialog must
    // be closed by the program (e.g. a child button calling the
    // `onClose` emit).
    let dismiss = find_keyword_prop(node, "dismiss-on-backdrop").unwrap_or("true");
    let close_policy = if dismiss == "false" {
        "Popup.CloseOnEscape"
    } else {
        "Popup.CloseOnEscape | Popup.CloseOnPressOutsideParent"
    };
    writeln!(out, "{inner_pad}closePolicy: {close_policy}").unwrap();

    // onClosed / onOpened — wire to the Mosaic emit signals. Popup's
    // own signals are past-tense (`closed`/`opened`); the host-side
    // Mosaic emits are present-tense (`onClose`/`onOpen`) per
    // UI29-1 §2.2.
    if let Some(emit_name) = find_emit_ref_prop(node, "onClose") {
        let camel = qml_signal_name(emit_name, ctx.signal_names)?;
        writeln!(out, "{inner_pad}onClosed: {camel}()").unwrap();
    }
    if let Some(emit_name) = find_emit_ref_prop(node, "onOpen") {
        let camel = qml_signal_name(emit_name, ctx.signal_names)?;
        writeln!(out, "{inner_pad}onOpened: {camel}()").unwrap();
    }

    // contentItem: ColumnLayout { ... children ... }. We always emit
    // the ColumnLayout — even when there are zero children and no
    // title — so the Popup has a well-defined body to anchor styling
    // and so the structural shape stays consistent across calls.
    writeln!(out, "{inner_pad}contentItem: ColumnLayout {{").unwrap();

    // Optional title row: bold Text as the first child of contentItem.
    if let Some(title_line) = build_dialog_title_text_line(node) {
        writeln!(out, "{content_pad}Text {{").unwrap();
        writeln!(out, "{content_pad}    {title_line}").unwrap();
        writeln!(out, "{content_pad}    {QML_PLAIN_TEXT}").unwrap();
        writeln!(out, "{content_pad}    font.bold: true").unwrap();
        writeln!(out, "{content_pad}}}").unwrap();
    }

    // Author's children — walked through the shared children walker so
    // nested meta-primitives (If/Else/For) get the same treatment they
    // get anywhere else in the tree. `is_stack: false` — a dialog
    // body is a normal column, not a Z-stack.
    out.push_str(&emit_qml_children(&node.children, depth + 2, false, ctx)?);

    writeln!(out, "{inner_pad}}}").unwrap();
    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

// =====================================================================
// UI29-2 — HostCheckbox / HostRadio emitters
// =====================================================================

/// Lower a `HostCheckbox` node (UI29-2, 17th kernel primitive) to a
/// QtQuick.Controls `CheckBox { ... }` block.
///
/// ## Property handling
///
/// | moslayout prop          | QML output                                    |
/// |---|---|
/// | `checked: slot: c`      | `checked: c` (bare identifier binding)        |
/// | `checked: true/false`   | `checked: true/false`                         |
/// | `disabled: slot: d`     | `enabled: !d` (polarity flip)                 |
/// | `disabled: true/false`  | `enabled: !true/!false`                       |
/// | `indeterminate: slot:i` | `tristate: true; checkState: i ? Qt.PartiallyChecked : (checked ? Qt.Checked : Qt.Unchecked)` |
/// | `label: "..."` / `slot:`| `text: "..."` / `text: <slot>`                |
/// | `onToggle: emit: onX`   | `onToggled: x(checked)` — Qt's `toggled(bool)` signal |
///
/// ## `onToggled` carries the new state
///
/// QtQuick `AbstractButton` (CheckBox's parent) exposes a
/// `toggled(bool checked)` signal. We forward the `checked` parameter
/// into the Mosaic emit call so the host sees the new state, matching
/// the kernel-canonical `onToggle(checked: bool)` payload.
fn emit_host_checkbox_qml(
    node: &LayoutNode,
    depth: usize,
    ctx: &EmitCtx,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner_pad = "    ".repeat(depth + 1);
    let mut out = String::new();
    writeln!(out, "{pad}CheckBox {{").unwrap();

    // Authored part styles. Without this the control read none at all, so
    // padding, background and opacity were dropped on Qt while every other
    // backend applied them (#14780).
    for line in host_control_style_qml_lines(node, ctx, QmlControlStyle::CHECKABLE) {
        writeln!(out, "{inner_pad}{line}").unwrap();
    }

    // text: <label> — same builder as HostButton's label attr.
    if let Some(line) = build_label_attribute(node) {
        writeln!(out, "{inner_pad}{line}").unwrap();
    }
    // …drawn as plain text when it is application data.
    for line in plain_label_content_item(node, PlainLabelKind::Checkable).unwrap_or_default() {
        writeln!(out, "{inner_pad}{line}").unwrap();
    }

    // checked: <slot or literal> — sourced from the `checked` prop.
    if let Some(line) = build_checked_attribute(node) {
        writeln!(out, "{inner_pad}{line}").unwrap();
    }

    // enabled: !<disabled> — same polarity flip HostButton uses.
    if let Some(line) = build_disabled_to_enabled_attribute(node) {
        writeln!(out, "{inner_pad}{line}").unwrap();
    }

    // tristate + checkState — only when the author wires `indeterminate`.
    // Qt's tri-state checkbox uses `Qt.Checked` / `Qt.Unchecked` /
    // `Qt.PartiallyChecked` for the three states. We rebuild the
    // checkState ternary so the indeterminate slot wins when truthy,
    // and the `checked` slot resolves the binary case otherwise.
    if let Some(slot) = find_slot_ref_prop(node, "indeterminate") {
        let camel = to_camel_case_first_lower(slot);
        validate_safe_identifier(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
        writeln!(out, "{inner_pad}tristate: true").unwrap();
        // The `checked` binding above is sufficient when indeterminate
        // is false; when it's true we override via checkState. This
        // matches Qt's documented behaviour for tri-state checkboxes.
        writeln!(
            out,
            "{inner_pad}checkState: {camel} ? Qt.PartiallyChecked : (checked ? Qt.Checked : Qt.Unchecked)"
        )
        .unwrap();
    }

    // onToggled: x(<arg>) — Qt fires `toggled(bool checked)` whenever
    // the user flips the checkbox.  Respect the signal's declared
    // arity: a parameterless `emit onToggle ;` gets invoked as
    // `x()`; a `emit onToggle ( value : bool )` (or any arity ≥ 1)
    // gets `x(checked)` since `checked` is the natural payload Qt
    // makes available in the signal-handler scope.
    //
    // The exception is an `( index : number )` signal inside a `For`
    // (UI29-2 §2.1.1): it gets the row index, exactly as a HostButton
    // would, because the toggle alone cannot say which row changed.
    if let Some(emit_name) = find_emit_ref_prop(node, "onToggle") {
        let camel = qml_signal_name(emit_name, ctx.signal_names)?;
        let wants_index = ctx.emits.iter().find(|e| e.name == emit_name).is_some_and(|e| {
            matches!(e.params.as_slice(), [param] if param.r#type == EmitPayloadType::Number)
        });
        let arg = if wants_index {
            host_button_signal_args(emit_name, ctx)
                .unwrap_or_else(|| "/* TODO: payload */".to_string())
        } else {
            pick_signal_arg_with(emit_name, ctx.emits, "checked").to_string()
        };
        writeln!(out, "{inner_pad}onToggled: {camel}({arg})").unwrap();
    }

    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

/// Lower a `HostRadio` node (UI29-2, 18th kernel primitive) to a
/// QtQuick.Controls `RadioButton { ... }` block.
///
/// ## Property handling
///
/// | moslayout prop          | QML output                                          |
/// |---|---|
/// | `checked: slot: c`      | `checked: c`                                        |
/// | `group: "..."`          | `ButtonGroup.group: "..."` *(deferred — see notes)* |
/// | `value: "..."`          | preserved as `// value: ...` annotation comment     |
/// | `disabled: slot: d`     | `enabled: !d`                                       |
/// | `label: ... / slot:`    | `text: "..."` / `text: <slot>`                      |
/// | `onSelect: emit: onX`   | `onCheckedChanged: if (checked) x(<value>)`         |
///
/// ## `onSelect` fires only on positive transition
///
/// Per UI29-2 §2.2, `onSelect` represents "this radio was chosen", not
/// "this radio was toggled". Qt's `RadioButton` exposes
/// `checkedChanged()` (no payload) whenever its checked state flips;
/// we gate the dispatch on `if (checked)` so a sibling-radio-caused
/// deselect doesn't dispatch.
///
/// ## Group coordination (`#13007`)
///
/// A literal `group: "..."` shared by 2+ `HostRadio`s anywhere in the
/// component gets real `ButtonGroup` exclusivity: `from_pipeline`
/// pre-scans the whole tree (see [`collect_radio_group_counts`]),
/// synthesises one `ButtonGroup { id: ... }` per qualifying group value
/// as an extra (non-visual) child of the root `Item`, and each member
/// radio attaches `ButtonGroup.group: <id>` to it — no restructuring of
/// the visual tree needed, since QML object `id`s are file-scoped (a
/// `ButtonGroup` doesn't need to be a visual sibling of the radios it
/// governs). A `slot:`-bound group, or a literal value with only one
/// member, keeps the pre-#13007 `// group: ...` comment-only behavior —
/// dynamic group membership isn't knowable at compile time, and a
/// single-member group has nothing to be exclusive with.
fn emit_host_radio_qml(
    node: &LayoutNode,
    depth: usize,
    ctx: &EmitCtx,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner_pad = "    ".repeat(depth + 1);
    let mut out = String::new();

    // `// group: ...` comment — preserves the group metadata for a
    // future structural pass. SAME line-comment injection vector as
    // the SwiftUI backend, so use the same newline-stripping fix.
    fn escape_for_line_comment(s: &str) -> String {
        let mut escaped = String::with_capacity(s.len());
        for c in s.chars() {
            match c {
                '\n' | '\r' => escaped.push(' '),
                other => escaped.push(other),
            }
        }
        escaped
    }
    let button_group_id: Option<&str> = find_string_prop(node, "group")
        .and_then(|g| ctx.radio_group_slugs.get(g).map(String::as_str));
    if let Some(g) = find_string_prop(node, "group") {
        writeln!(out, "{pad}// group: {}", escape_for_line_comment(g)).unwrap();
    } else if let Some(slot) = find_slot_ref_prop(node, "group") {
        let camel = to_camel_case_first_lower(slot);
        validate_safe_identifier(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
        writeln!(out, "{pad}// group: slot {camel}").unwrap();
    }

    // `// value: ...` annotation — Qt's RadioButton has no native
    // `value` slot (ButtonGroup tracks the checkedButton instance, not
    // an arbitrary value). The author's value: prop carries through as
    // a payload to the dispatch call below; we also surface it as a
    // comment so the metadata is visible in the generated source.
    let value_for_dispatch: String = if let Some(v) = find_string_prop(node, "value") {
        writeln!(out, "{pad}// value: {}", escape_for_line_comment(v)).unwrap();
        format!("\"{}\"", escape_qml_string(v))
    } else if let Some(slot) = find_slot_ref_prop(node, "value") {
        let camel = to_camel_case_first_lower(slot);
        validate_safe_identifier(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
        writeln!(out, "{pad}// value: slot {camel}").unwrap();
        camel
    } else {
        "\"\"".to_string()
    };

    writeln!(out, "{pad}RadioButton {{").unwrap();

    // Authored part styles. Without this the control read none at all, so
    // padding, background and opacity were dropped on Qt while every other
    // backend applied them (#14780).
    for line in host_control_style_qml_lines(node, ctx, QmlControlStyle::CHECKABLE) {
        writeln!(out, "{inner_pad}{line}").unwrap();
    }

    // ButtonGroup.group: <id> — real exclusivity for a shared literal
    // group with 2+ members (#13007).
    if let Some(id) = button_group_id {
        writeln!(out, "{inner_pad}ButtonGroup.group: {id}").unwrap();
    }

    // text: <label>.
    if let Some(line) = build_label_attribute(node) {
        writeln!(out, "{inner_pad}{line}").unwrap();
    }
    // …drawn as plain text when it is application data.
    for line in plain_label_content_item(node, PlainLabelKind::Checkable).unwrap_or_default() {
        writeln!(out, "{inner_pad}{line}").unwrap();
    }

    // checked: <slot or literal>.
    if let Some(line) = build_checked_attribute(node) {
        writeln!(out, "{inner_pad}{line}").unwrap();
    }

    // enabled: !<disabled>.
    if let Some(line) = build_disabled_to_enabled_attribute(node) {
        writeln!(out, "{inner_pad}{line}").unwrap();
    }

    // onCheckedChanged: positive-transition-gated dispatch.
    // Respect signal arity: a parameterless `emit onSelect ;` gets
    // invoked as `x()`; a ≥1-arity signal gets the value payload
    // computed above (`value_for_dispatch`).
    if let Some(emit_name) = find_emit_ref_prop(node, "onSelect") {
        let camel = qml_signal_name(emit_name, ctx.signal_names)?;
        let arity = ctx
            .emits
            .iter()
            .find(|e| e.name == *emit_name)
            .map(|e| e.params.len())
            .unwrap_or(0);
        let call_args = if arity == 0 {
            String::new()
        } else {
            value_for_dispatch.clone()
        };
        writeln!(
            out,
            "{inner_pad}onCheckedChanged: if (checked) {camel}({call_args})"
        )
        .unwrap();
    }

    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

/// Lower `HostSlider` to QtQuick.Controls' native adjustable `Slider`.
///
/// `moved()` fires on every user-driven drag tick without echoing controlled
/// value updates. `pressedChanged` supplies release-time commit semantics; the
/// current native value is read after `pressed` becomes false. A module alias
/// avoids recursively resolving a user component that is itself named Slider.
fn emit_host_slider_qml(
    node: &LayoutNode,
    depth: usize,
    ctx: &EmitCtx,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let number_expr = |name: &str, default: &str| -> Result<String, PipelineEmitError> {
        let Some(prop) = node.props.iter().find(|prop| prop.name == name) else {
            return Ok(default.to_string());
        };
        match &prop.value {
            LayoutPropValue::SlotRef(slot) => {
                let field = to_camel_case_first_lower(slot);
                validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
                Ok(format!("mosaicRoot.{field}"))
            }
            LayoutPropValue::Number(number) => Ok(number.to_string()),
            LayoutPropValue::Expr(expression) => Ok(expression.clone()),
            _ => Ok(default.to_string()),
        }
    };

    let mut out = String::new();
    writeln!(out, "{pad}MosaicControls.Slider {{").unwrap();

    // Authored part styles. Without this the control read none at all, so
    // padding, background and opacity were dropped on Qt while every other
    // backend applied them (#14780).
    for line in host_control_style_qml_lines(node, ctx, QmlControlStyle::SLIDER) {
        writeln!(out, "{inner}{line}").unwrap();
    }
    writeln!(out, "{inner}value: {}", number_expr("value", "0")?).unwrap();
    writeln!(out, "{inner}from: {}", number_expr("min", "0")?).unwrap();
    writeln!(out, "{inner}to: {}", number_expr("max", "100")?).unwrap();
    let step = number_expr("step", "1")?;
    writeln!(out, "{inner}stepSize: {step}").unwrap();
    if let Some(accessible_name) = build_text_accessible_name_attribute(node) {
        writeln!(out, "{inner}{accessible_name}").unwrap();
    }
    match node
        .props
        .iter()
        .find(|prop| prop.name == "step")
        .map(|prop| &prop.value)
    {
        Some(LayoutPropValue::Number(value)) if *value <= 0.0 => {}
        Some(LayoutPropValue::SlotRef(_) | LayoutPropValue::Expr(_)) => {
            writeln!(out, "{inner}snapMode: stepSize > 0 ? MosaicControls.Slider.SnapAlways : MosaicControls.Slider.NoSnap").unwrap();
        }
        _ => {
            writeln!(out, "{inner}snapMode: MosaicControls.Slider.SnapAlways").unwrap();
        }
    }
    if let Some(prop) = node.props.iter().find(|prop| prop.name == "disabled") {
        let enabled = match &prop.value {
            LayoutPropValue::SlotRef(slot) => {
                let field = to_camel_case_first_lower(slot);
                validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
                format!("!mosaicRoot.{field}")
            }
            LayoutPropValue::Keyword(value) if value == "true" || value == "false" => {
                format!("!{value}")
            }
            _ => "true".to_string(),
        };
        writeln!(out, "{inner}enabled: {enabled}").unwrap();
    }
    if let Some(emit_name) = find_emit_ref_prop(node, "onChange") {
        let signal = qml_signal_name(emit_name, ctx.signal_names)?;
        let arg = pick_signal_arg_with(emit_name, ctx.emits, "value");
        writeln!(out, "{inner}onMoved: mosaicRoot.{signal}({arg})").unwrap();
    }
    if let Some(emit_name) = find_emit_ref_prop(node, "onCommit") {
        let signal = qml_signal_name(emit_name, ctx.signal_names)?;
        let arg = pick_signal_arg_with(emit_name, ctx.emits, "value");
        writeln!(
            out,
            "{inner}onPressedChanged: if (!pressed) mosaicRoot.{signal}({arg})"
        )
        .unwrap();
    }
    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

/// Lower `HostProgressRing` to a hand-drawn determinate arc (#13176).
///
/// Qt Quick Controls 2 has no off-the-shelf circular *determinate*
/// progress control: `ProgressBar` is linear, and `BusyIndicator`
/// (already used above for the `Icon(glyph: "spinner")` case) is
/// indeterminate-only with no `value` property. Unlike every other
/// backend in this cascade (XAML's `ProgressRing`, Flutter's and
/// Compose's `CircularProgressIndicator`), there is no native ring
/// widget to reuse here — this draws the arc by hand with
/// `Shape`/`ShapePath`/`PathAngleArc` from `QtQuick.Shapes`, the same
/// module already imported for `Path`'s `line`/`curve` kinds (UI39).
/// `PathAngleArc` takes a center, radii, a start angle, and a sweep
/// angle in degrees; `-90` starts the arc at 12 o'clock (matching every
/// other backend's ring orientation) and the sweep is `360 *
/// (value / 100)`.
///
/// `value` is required and supports the same `Number`/`SlotRef`/`Expr`
/// three-way binding every other numeric prop has (unlike `Path`'s
/// coordinate props, which explicitly reject binding) — the whole
/// point of this primitive is rendering a live `ring-percent-value`.
/// The `sweepAngle` binding embeds `value_expr` directly (already
/// either a literal or fully qualified via `mosaicRoot.`), and a
/// sibling `property real value` is declared on the `Shape` for Qt's
/// generic accessibility bridge (`QAccessibleQuickItem`, which wraps
/// every `QQuickItem`, not just hand-coded C++ controls) to pick up via
/// `QAccessibleValueInterface` property introspection — matching this
/// crate's role+name accessibility convention (`Accessible.role` +
/// `Accessible.name`, reused from `build_text_accessible_name_attribute`)
/// for every other primitive.
///
/// `centerX`/`centerY`/`radiusX`/`radiusY` are literal numbers computed
/// here in Rust from the part's `width`/`height` style (falling back to
/// TaskApp's own 34px `ring-circle` size if unstyled) — the same
/// "compute geometry as plain numbers at emit time" approach `Path`'s
/// `circle` kind already uses, and required here for a real reason
/// found empirically (see below), not just consistency: a first attempt
/// read `width`/`height` back from the `Shape` itself via QML property
/// bindings so the arc would track live resizes, but `Shape` derives
/// its own `implicitWidth`/`implicitHeight` from its *contained path's*
/// rendered bounding box by default — and that bounding box depends on
/// `PathAngleArc`'s radii, which depended on `Shape.width`/`.height`,
/// which (via the default `width: implicitWidth` binding) depended back
/// on the bounding box: a genuine circular binding loop, confirmed by a
/// real `qml` runtime run reporting "Binding loop detected for property
/// implicitWidth" and rendering a garbage near-zero ring. Computing the
/// radii as plain Rust numbers breaks the cycle at its root — matching
/// how mosstyle's `width`/`height` are themselves always static literal
/// pixel values in every real usage anyway (there's no "live-resizing
/// ring" case this loses).
///
/// Verified against the real, complete generated output (not just an
/// isolated hand-written probe): compiled a real `.mil`/`.mll`/`.msl`
/// triple through `mosaic-compile --backend qt`, then ran the exact
/// generated file through `qmllint` (clean) and a real `qml` runtime
/// window (Qt 6.8.1, the version this repo pins), cycling `value`
/// through 0, 50, 100, and a fractional 33.5 with no crash, no binding
/// loop warning, and no `ReferenceError` (the first draft's unqualified
/// `width`/`height`/`value` references inside `PathAngleArc` — legal
/// and correctly resolved in an isolated single-component probe —
/// threw `ReferenceError: value is not defined` at runtime once
/// embedded in the real generated file's deeper structure under
/// `pragma ComponentBehavior: Bound`; this rewrite avoids the whole
/// class of bug by never relying on unqualified lookups for numbers
/// that are already known at emit time).
fn emit_host_progress_ring_qml(
    node: &LayoutNode,
    depth: usize,
    ctx: &EmitCtx,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let nested = "    ".repeat(depth + 2);

    let value_expr = required_progress_ring_value(node)?;
    let props = part_style_props(node, ctx).unwrap_or(&[]);
    let stroke_color = style_prop(props, "color")
        .and_then(qml_hex_color_or_none)
        .unwrap_or_else(|| "#808080".to_string());
    let ring_px = |prop_name: &str| -> f64 {
        style_prop(props, prop_name)
            .and_then(qml_px_or_none)
            .and_then(|value| value.parse::<f64>().ok())
            .unwrap_or(34.0)
    };
    let width = ring_px("width");
    let height = ring_px("height");
    let stroke_width = 3.0_f64;
    let center_x = width / 2.0;
    let center_y = height / 2.0;
    let radius_x = (width - stroke_width) / 2.0;
    let radius_y = (height - stroke_width) / 2.0;

    let mut out = String::new();
    writeln!(out, "{pad}Shape {{").unwrap();
    writeln!(out, "{inner}property real value: {value_expr}").unwrap();
    writeln!(out, "{inner}width: {width}").unwrap();
    writeln!(out, "{inner}height: {height}").unwrap();
    writeln!(out, "{inner}Layout.preferredWidth: {width}").unwrap();
    writeln!(out, "{inner}Layout.preferredHeight: {height}").unwrap();
    writeln!(out, "{inner}antialiasing: true").unwrap();
    writeln!(out, "{inner}Accessible.role: Accessible.ProgressBar").unwrap();
    if let Some(accessible_name) = build_text_accessible_name_attribute(node) {
        writeln!(out, "{inner}{accessible_name}").unwrap();
    }
    writeln!(out, "{inner}ShapePath {{").unwrap();
    writeln!(out, "{nested}strokeColor: \"{stroke_color}\"").unwrap();
    writeln!(out, "{nested}strokeWidth: {stroke_width}").unwrap();
    writeln!(out, "{nested}fillColor: \"transparent\"").unwrap();
    writeln!(out, "{nested}capStyle: ShapePath.RoundCap").unwrap();
    writeln!(out, "{nested}PathAngleArc {{").unwrap();
    writeln!(out, "{nested}    centerX: {center_x}").unwrap();
    writeln!(out, "{nested}    centerY: {center_y}").unwrap();
    writeln!(out, "{nested}    radiusX: {radius_x}").unwrap();
    writeln!(out, "{nested}    radiusY: {radius_y}").unwrap();
    writeln!(out, "{nested}    startAngle: -90").unwrap();
    writeln!(out, "{nested}    sweepAngle: 360 * ({value_expr}) / 100").unwrap();
    writeln!(out, "{nested}}}").unwrap();
    writeln!(out, "{inner}}}").unwrap();
    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

/// Read `HostProgressRing`'s required `value` prop's
/// `Number`/`SlotRef`/`Expr` three-way binding — a missing prop is a
/// clear compile error, not a silent default (unlike `HostSlider`'s
/// optional `min`/`max`/`step`, which fall back to a sensible default
/// when absent).
fn required_progress_ring_value(node: &LayoutNode) -> Result<String, PipelineEmitError> {
    let Some(prop) = node.props.iter().find(|prop| prop.name == "value") else {
        return Err(PipelineEmitError::UnknownPrimitive(
            "HostProgressRing missing required prop 'value:'".to_string(),
        ));
    };
    match &prop.value {
        LayoutPropValue::SlotRef(slot) => {
            let field = to_camel_case_first_lower(slot);
            validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            Ok(format!("mosaicRoot.{field}"))
        }
        LayoutPropValue::Number(number) => Ok(number.to_string()),
        LayoutPropValue::Expr(expression) => Ok(expression.clone()),
        _ => Err(PipelineEmitError::UnknownPrimitive(
            "HostProgressRing missing required prop 'value:'".to_string(),
        )),
    }
}

// =====================================================================
// UI29-4 — HostLink / HostTooltip / HostNumberInput emitters
// =====================================================================

/// #13052: is `href` a URI whose scheme is safe to hand to
/// `Qt.openUrlExternally`, i.e. the OS shell launcher? Allowlists
/// `http`/`https`/`mailto` (case-insensitive scheme token per RFC 3986
/// §3.1), and additionally requires a non-empty `//`-authority for
/// `http`/`https` (mirrors `mosaic-emit-xaml`'s `has_allowed_uri_scheme`,
/// added in #12038 for the identical XAML `NavigateUri` gap).
fn has_allowed_uri_scheme(href: &str) -> bool {
    const ALLOWED: [&str; 3] = ["http", "https", "mailto"];
    let Some(colon) = href.find(':') else {
        return false;
    };
    let scheme = &href[..colon];
    let mut chars = scheme.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphabetic() {
        return false;
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.') {
        return false;
    }
    if !ALLOWED.iter().any(|s| s.eq_ignore_ascii_case(scheme)) {
        return false;
    }
    if scheme.eq_ignore_ascii_case("mailto") {
        return true;
    }
    let Some(authority_onward) = href[colon + 1..].strip_prefix("//") else {
        return false;
    };
    !authority_onward.starts_with(['/', '?', '#']) && !authority_onward.is_empty()
}

/// Lower a `HostLink` node (UI29-4, 19th kernel primitive) to a QML
/// rich-text `Text` element with `onLinkActivated`.
///
/// ## Why `Text` with rich-text, not a control
///
/// QtQuick has no first-class hyperlink widget. The idiomatic
/// pattern is `Text { textFormat: Text.RichText; text: "<a href='...'>
/// label</a>"; onLinkActivated: Qt.openUrlExternally(link) }`. We
/// emit exactly that shape, with the `<a>` tag built from the
/// author's `href:` and `label:` props.
///
/// ## Property handling
///
/// | moslayout prop      | QML output                                                 |
/// |---|---|
/// | `href: "..."`       | embedded in the rich-text as `<a href="...">`             |
/// | `label: "..."`      | the visible link text inside `<a>...</a>`                 |
/// | `target: new-tab`   | `onLinkActivated: Qt.openUrlExternally(link)` (always external — Qt has no in-window tab concept; new-tab and same map to the same external-browser call) |
/// | `external: false`   | `onLinkActivated: x()` — dispatches the emit instead of opening, letting the host route in-app |
/// | `onActivate: emit`  | dispatched on link activation                             |
fn emit_host_link_qml(
    node: &LayoutNode,
    depth: usize,
    ctx: &EmitCtx,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let mut out = String::new();

    let href = find_string_prop(node, "href").unwrap_or("#");
    // Two-layer escaping. The author's strings are embedded inside
    // an HTML payload that is itself embedded inside a QML double-
    // quoted string literal. Each layer needs its own escaping:
    //
    //   layer 1: HTML — `&` `<` `>` and (for href/label both, since
    //                     label may contain `"` that closes inner
    //                     attrs in future tag additions) `"` -> entities
    //   layer 2: QML  — backslash and double-quote -> `\\` and `\"`
    //
    // Skipping either layer is exploitable. A bare `\` in the
    // author's string would otherwise eat the closing QML quote.
    // A bare `"` in label would otherwise break out of an inner
    // HTML attribute. Both vectors caught by security review.
    fn html_entity_encode(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }
    let href_html = html_entity_encode(href);
    let rich_text = host_link_rich_text_expr(node, href, &href_html)?;

    writeln!(out, "{pad}Text {{").unwrap();
    writeln!(out, "{inner}textFormat: Text.RichText").unwrap();
    writeln!(out, "{inner}text: {rich_text}").unwrap();

    // onLinkActivated wiring:
    //   - external: false + onActivate -> dispatch emit, don't open
    //   - onActivate alone               -> dispatch AND open externally
    //   - bare (no onActivate)            -> open externally
    let external_false = matches!(find_keyword_prop(node, "external"), Some("false"));
    let on_activate = find_emit_ref_prop(node, "onActivate");

    // #13052: reject rather than escape. Only validate when `href` can
    // actually reach `Qt.openUrlExternally(link)`. Per the
    // `handler_body` match below, that's every combination EXCEPT
    // `external: false` + `onActivate` present (dispatch-only) --
    // critically, `external: false` with NO `onActivate` still falls
    // to the `(_, None) => Qt.openUrlExternally(link)` arm, so
    // `external_false` alone is not a safe exemption (a first review
    // pass of #13052 got this wrong; caught and fixed in the same
    // PR). Only that one dispatch-only combination lets an
    // `href: "#"`-style routing placeholder skip validation -- every
    // other shape reaches the sink and must be checked. No escaping
    // done further down makes an unsafe scheme safe, so this has to
    // reject rather than sanitize. Mirrors the XAML backend's
    // `NavigateUri` fix (#12038). There is no dynamic (`slot:`) href
    // path in this backend today, so this compile-time check on the
    // literal is the only validation needed.
    let reaches_open_url_externally = !(external_false && on_activate.is_some());
    if reaches_open_url_externally && !has_allowed_uri_scheme(href) {
        return Err(PipelineEmitError::UnsafeUriScheme(href.to_string()));
    }

    let handler_body: String = match (external_false, on_activate) {
        (true, Some(emit)) => {
            // Pure in-app routing — dispatch only.  Respect signal
            // arity: arity-0 → `e()`; arity ≥1 → `e(link)` (Qt's
            // onLinkActivated handler scope exposes the activated
            // URL as `link`).
            let camel = qml_signal_name(emit, ctx.signal_names)?;
            let arg = host_link_signal_args(emit, ctx).unwrap_or_default();
            format!("{camel}({arg})")
        }
        (false, Some(emit)) => {
            let camel = qml_signal_name(emit, ctx.signal_names)?;
            let arg = host_link_signal_args(emit, ctx).unwrap_or_default();
            // Dispatch AND open externally.
            format!("{{ {camel}({arg}); Qt.openUrlExternally(link); }}")
        }
        (_, None) => "Qt.openUrlExternally(link)".to_string(),
    };
    writeln!(out, "{inner}onLinkActivated: {handler_body}").unwrap();

    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

fn host_link_rich_text_expr(
    node: &LayoutNode,
    fallback_href: &str,
    href_html: &str,
) -> Result<String, PipelineEmitError> {
    fn html_entity_encode(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }

    if let Some(label) = find_string_prop(node, "label") {
        let label_html = html_entity_encode(label);
        let rich_text_raw = format!(r#"<a href="{href_html}">{label_html}</a>"#);
        return Ok(format!("\"{}\"", escape_qml_string(&rich_text_raw)));
    }

    let label_expr = if let Some(slot) = find_slot_ref_prop(node, "label") {
        let camel = to_camel_case_first_lower(slot);
        validate_safe_identifier(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
        Some(camel)
    } else if let Some(keyword) = find_keyword_prop(node, "label") {
        let camel = to_camel_case_first_lower(keyword);
        validate_safe_identifier(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
        Some(camel)
    } else {
        None
    };

    if let Some(label_expr) = label_expr {
        let prefix = escape_qml_string(&format!(r#"<a href="{href_html}">"#));
        let suffix = escape_qml_string("</a>");
        let escaped_label = qml_html_escape_expr(&label_expr);
        Ok(format!("\"{prefix}\" + {escaped_label} + \"{suffix}\""))
    } else {
        let label_html = html_entity_encode(fallback_href);
        let rich_text_raw = format!(r#"<a href="{href_html}">{label_html}</a>"#);
        Ok(format!("\"{}\"", escape_qml_string(&rich_text_raw)))
    }
}

fn qml_html_escape_expr(expr: &str) -> String {
    format!(
        "String({expr}).replace(/&/g, \"&amp;\").replace(/</g, \"&lt;\").replace(/>/g, \"&gt;\").replace(/\"/g, \"&quot;\")"
    )
}

fn host_link_signal_args(emit_name: &str, ctx: &EmitCtx) -> Option<String> {
    let Some(emit) = ctx.emits.iter().find(|e| e.name == emit_name) else {
        return Some("link".to_string());
    };
    if emit.params.is_empty() {
        return Some(String::new());
    }
    if emit.params.len() != 1 {
        return None;
    }

    let field = to_camel_case_first_lower(&emit.params[0].name);
    if field == "href" {
        return match &emit.params[0].r#type {
            EmitPayloadType::Text => Some("link".to_string()),
            _ => None,
        };
    }

    match &emit.params[0].r#type {
        EmitPayloadType::Text | EmitPayloadType::Color | EmitPayloadType::Component(_) => ctx
            .enclosing_item
            .clone()
            .or_else(|| Some("link".to_string())),
        EmitPayloadType::Number => ctx.enclosing_index.clone(),
        EmitPayloadType::Bool => None,
    }
}

/// Lower a `HostTooltip` node (UI29-4, 20th kernel primitive) to a
/// QML wrapping `Item` with `ToolTip.text` + `ToolTip.visible` on
/// hover. The single child is the wrapped element.
///
/// ## Generated shape
///
/// ```qml
/// Item {
///     ToolTip.text: "..."
///     ToolTip.visible: hoverHandler.hovered
///     HoverHandler { id: hoverHandler }
///     /* child(ren) here */
/// }
/// ```
///
/// `HoverHandler` (QtQuick 2.12+) gives the hover state without
/// needing a `MouseArea` (which would intercept clicks on the child).
fn emit_host_tooltip_qml(
    node: &LayoutNode,
    depth: usize,
    ctx: &EmitCtx,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let mut out = String::new();

    let text = find_string_prop(node, "text").unwrap_or("");
    let escaped = escape_qml_string(text);

    writeln!(out, "{pad}Item {{").unwrap();
    // `HostTooltip` is a pure decorator: it contributes no visuals of its
    // own, only the attached `ToolTip` properties and a hover handler.
    // The wrapper must therefore be transparent to layout and report the
    // wrapped child's size, or the tooltip silently collapses whatever it
    // decorates (see [`content_sizing_lines`]). Children here are walked
    // with `is_stack: false`, so none of them anchors back to this item
    // and `childrenRect` is loop-free.
    out.push_str(&content_sizing_lines(depth + 1));
    writeln!(out, "{inner}ToolTip.text: \"{escaped}\"").unwrap();
    writeln!(out, "{inner}ToolTip.visible: hoverHandler.hovered").unwrap();
    writeln!(out, "{inner}HoverHandler {{ id: hoverHandler }}").unwrap();

    // Walk children (the wrapped element) through the standard children
    // walker so nested kernel primitives lower normally.
    out.push_str(&emit_qml_children(&node.children, depth + 1, false, ctx)?);

    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

/// Lower UI29-6's pane/detail primitive to Qt Quick Controls' native
/// `SplitView`. Qt owns the splitter, preferred pane width, keyboard focus,
/// and pane landmark semantics. It does not own adaptive collapse, so
/// `collapse: auto` remains recorded separately as the non-gating
/// `interaction.navigation-split-collapse-static` behaviour degradation.
fn emit_host_navigation_split_qml(
    node: &LayoutNode,
    depth: usize,
    ctx: &EmitCtx<'_>,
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

    let title = match node
        .props
        .iter()
        .find(|prop| prop.name == "pane-title")
        .map(|prop| &prop.value)
    {
        Some(LayoutPropValue::String(value)) => {
            format!("\"{}\"", escape_qml_string(value))
        }
        Some(LayoutPropValue::SlotRef(name)) => {
            let field = to_camel_case_first_lower(name);
            validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            format!("mosaicRoot.{field}")
        }
        Some(LayoutPropValue::Keyword(name)) => {
            let field = to_camel_case_first_lower(name);
            validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            field
        }
        Some(LayoutPropValue::Expr(expression)) => format!("({})", expression.trim()),
        Some(LayoutPropValue::Number(number)) => format!("\"{number}\""),
        Some(LayoutPropValue::EmitRef(_)) => {
            return Err(PipelineEmitError::UnknownPrimitive(
                "HostNavigationSplit `pane-title` takes text, not an emit reference".to_string(),
            ));
        }
        None => "\"\"".to_string(),
    };

    match node
        .props
        .iter()
        .find(|prop| prop.name == "collapse")
        .map(|prop| &prop.value)
    {
        None => {}
        Some(LayoutPropValue::Keyword(value)) if value == "auto" || value == "never" => {}
        Some(_) => {
            return Err(PipelineEmitError::UnknownPrimitive(
                "HostNavigationSplit `collapse` takes the keyword `auto` or `never`".to_string(),
            ));
        }
    }

    let pane_qml = inject_anchors_fill_parent(&emit_qml_tree(pane, depth + 2, ctx)?, depth + 2);
    let detail_qml = inject_anchors_fill_parent(&emit_qml_tree(detail, depth + 2, ctx)?, depth + 2);

    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let wrapper = "    ".repeat(depth + 2);
    let mut out = String::new();
    writeln!(out, "{pad}SplitView {{").unwrap();
    writeln!(out, "{inner}orientation: Qt.Horizontal").unwrap();
    // #15833 -- how this thing gets a size, which it previously did not.
    //
    // `Layout.fillWidth` / `Layout.fillHeight` are attached properties of
    // `QtQuick.Layouts`. They do something only inside a `RowLayout`,
    // `ColumnLayout` or `GridLayout`; anywhere else QML accepts them in
    // silence and ignores them. The component root this emitter generates
    // is a plain `Item` (see the module note on the wrapper), so at depth 1
    // both lines were inert -- and `SplitView`, unlike `RowLayout`, derives
    // NO implicit size from its panes. No anchors, no layout, no implicit
    // size: the whole split measured 0 x 0 and drew nothing, at every
    // window size. Measured, not inferred: root item 1200, SplitView 0.
    //
    // So anchor to the parent when the parent is the component root, which
    // is the shape every consumer has (the shell IS the split). Deeper in
    // the tree the parent may be a real layout, where anchors are an error
    // ("cannot specify anchors for items inside Layout") and the attached
    // properties are the correct mechanism -- and a split nested as another
    // split's pane or detail already has `anchors.fill: parent` injected by
    // `inject_anchors_fill_parent` above.
    if depth == 1 {
        writeln!(out, "{inner}anchors.fill: parent").unwrap();
    } else {
        writeln!(out, "{inner}Layout.fillWidth: true").unwrap();
        writeln!(out, "{inner}Layout.fillHeight: true").unwrap();
    }
    if let Some(part) = node.part_name.as_deref() {
        writeln!(out, "{inner}objectName: \"{}\"", escape_qml_string(part)).unwrap();
    }

    writeln!(out, "{inner}Item {{").unwrap();
    writeln!(
        out,
        "{wrapper}implicitWidth: children.length > 0 ? children[0].implicitWidth : 0"
    )
    .unwrap();
    writeln!(
        out,
        "{wrapper}implicitHeight: children.length > 0 ? children[0].implicitHeight : 0"
    )
    .unwrap();
    if let Some(width) = find_number_prop(node, "pane-width") {
        writeln!(out, "{wrapper}SplitView.preferredWidth: {width}").unwrap();
    }
    writeln!(out, "{wrapper}Accessible.role: Accessible.Pane").unwrap();
    writeln!(out, "{wrapper}Accessible.name: {title}").unwrap();
    out.push_str(&pane_qml);
    writeln!(out, "{inner}}}").unwrap();

    writeln!(out, "{inner}Item {{").unwrap();
    writeln!(
        out,
        "{wrapper}implicitWidth: children.length > 0 ? children[0].implicitWidth : 0"
    )
    .unwrap();
    writeln!(
        out,
        "{wrapper}implicitHeight: children.length > 0 ? children[0].implicitHeight : 0"
    )
    .unwrap();
    writeln!(out, "{wrapper}SplitView.fillWidth: true").unwrap();
    out.push_str(&detail_qml);
    writeln!(out, "{inner}}}").unwrap();
    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

/// Lower a `HostNumberInput` node (UI29-4, 21st kernel primitive)
/// to a QtQuick.Controls `TextField` with a `DoubleValidator`.
/// This preserves decimal `number` payloads for scheduler options such
/// as ease factors and interval multipliers.
///
/// ## Property handling
///
/// | moslayout prop  | QML output                                |
/// |---|---|
/// | `value: slot|n` | `text: String(<bare-identifier>|n)`          |
/// | `placeholder`   | `placeholderText: "..."` / `placeholderText: x` |
/// | `min: <n>`      | `validator.bottom: <n>`                     |
/// | `max: <n>`      | `validator.top: <n>`                        |
/// | `disabled: ...` | `enabled: !d` (polarity flip)               |
/// | `onChange: emit`| `onTextEdited` parses and dispatches `nextValue` |
fn emit_host_number_input_qml(
    node: &LayoutNode,
    depth: usize,
    ctx: &EmitCtx,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let validator_inner = "    ".repeat(depth + 2);
    let mut out = String::new();
    writeln!(out, "{pad}TextField {{").unwrap();

    // Authored part styles. Without this the control read none at all, so
    // padding, background and opacity were dropped on Qt while every other
    // backend applied them (#14780).
    for line in host_control_style_qml_lines(node, ctx, QmlControlStyle::TEXT_ENTRY) {
        writeln!(out, "{inner}{line}").unwrap();
    }

    // value:
    if let Some(slot) = find_slot_ref_prop(node, "value") {
        let camel = to_camel_case_first_lower(slot);
        if is_safe_identifier(&camel) {
            writeln!(out, "{inner}text: String({camel})").unwrap();
        }
    } else if let Some(n) = find_number_prop(node, "value") {
        writeln!(out, "{inner}text: String({n})").unwrap();
    }

    // placeholder — a literal or a bound value, through the same lowering
    // as HostInput (EM-14: this read literals only).
    if let Some(line) = build_placeholder_text_attribute(node)? {
        writeln!(out, "{inner}{line}").unwrap();
    }
    writeln!(out, "{inner}inputMethodHints: Qt.ImhFormattedNumbersOnly").unwrap();
    writeln!(out, "{inner}validator: DoubleValidator {{").unwrap();
    writeln!(out, "{validator_inner}decimals: 12").unwrap();
    if let Some(n) = find_number_prop(node, "min") {
        writeln!(out, "{validator_inner}bottom: {n}").unwrap();
    }
    if let Some(n) = find_number_prop(node, "max") {
        writeln!(out, "{validator_inner}top: {n}").unwrap();
    }
    writeln!(out, "{inner}}}").unwrap();

    // disabled -> enabled: !d (polarity flip; same shape as HostButton).
    if let Some(line) = build_disabled_to_enabled_attribute(node) {
        writeln!(out, "{inner}{line}").unwrap();
    }

    // onChange -> onTextEdited. Respect signal arity: arity-0 →
    // `e()`; arity ≥1 → `e(nextValue)`.
    if let Some(emit_name) = find_emit_ref_prop(node, "onChange") {
        let camel = qml_signal_name(emit_name, ctx.signal_names)?;
        let arg = pick_signal_arg_with(emit_name, ctx.emits, "nextValue");
        writeln!(out, "{inner}onTextEdited: {{").unwrap();
        writeln!(out, "{validator_inner}const nextValue = Number(text)").unwrap();
        writeln!(
            out,
            "{validator_inner}if (text.length > 0 && !isNaN(nextValue)) {{ {camel}({arg}) }}"
        )
        .unwrap();
        writeln!(out, "{inner}}}").unwrap();
    }

    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

/// The QML boolean for a `HostButton`'s `selected:` (UI86), or `None` when
/// the prop is absent or is not a state (a string or number, which the
/// artifact builder reports). Every dynamic value is wrapped in `Boolean()`
/// so the attached property only ever receives a boolean. Unlike
/// `build_checked_attribute`, an expression is lowered rather than silently
/// becoming `false`.
fn host_button_selected_qml(node: &LayoutNode) -> Result<Option<String>, PipelineEmitError> {
    match node
        .props
        .iter()
        .find(|prop| prop.name == "selected")
        .map(|prop| &prop.value)
    {
        Some(LayoutPropValue::Keyword(k)) if k == "true" || k == "false" => Ok(Some(k.clone())),
        Some(LayoutPropValue::SlotRef(name)) | Some(LayoutPropValue::Keyword(name)) => {
            let camel = to_camel_case_first_lower(name);
            validate_safe_identifier(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
            Ok(Some(format!("Boolean({camel})")))
        }
        Some(LayoutPropValue::Expr(expr)) if !expr.trim().is_empty() => {
            Ok(Some(format!("Boolean({})", expr.trim())))
        }
        _ => Ok(None),
    }
}

/// Whether a `HostButton`'s authored `selected:` reaches
/// `Accessible.checked`. The artifact builder asks this same predicate.
pub fn host_button_selected_is_native(node: &LayoutNode) -> bool {
    matches!(host_button_selected_qml(node), Ok(Some(_)))
}

/// Build the `checked: <slot|literal>` attribute used by both
/// `HostCheckbox` and `HostRadio`. Mirrors `build_open_attribute` for
/// `HostDialog`'s `visible:` prop — same shape, just a different
/// destination attribute name.
fn build_checked_attribute(node: &LayoutNode) -> Option<String> {
    let prop = node.props.iter().find(|p| p.name == "checked")?;
    Some(match &prop.value {
        LayoutPropValue::SlotRef(s) => {
            let camel = to_camel_case_first_lower(s);
            if is_safe_identifier(&camel) {
                format!("checked: {camel}")
            } else {
                "checked: false".to_string()
            }
        }
        LayoutPropValue::Keyword(k) if k == "true" || k == "false" => {
            format!("checked: {k}")
        }
        // Inside a `For` the state is usually a loop binding or a row
        // expression such as `row[4]`, a "1"/"" text marker, read by
        // truthiness like HostButton's `selected:` (UI29-2 §2.1).
        LayoutPropValue::Keyword(binding) => {
            let camel = to_camel_case_first_lower(binding);
            if is_safe_identifier(&camel) {
                format!("checked: Boolean({camel})")
            } else {
                "checked: false".to_string()
            }
        }
        LayoutPropValue::Expr(expr) if !expr.trim().is_empty() => {
            format!("checked: Boolean({})", expr.trim())
        }
        _ => "checked: false".to_string(),
    })
}

/// Build the `visible: ...` attribute for a `HostDialog` from its
/// `open` prop. Same shape as `build_read_only_attribute` — accepts a
/// slot ref or the `true`/`false` keyword literals. Returns `None`
/// when the prop is absent so the caller can pick a sensible default.
fn build_open_attribute(node: &LayoutNode) -> Option<String> {
    let prop = node.props.iter().find(|p| p.name == "open")?;
    Some(match &prop.value {
        LayoutPropValue::SlotRef(s) => {
            let camel = to_camel_case_first_lower(s);
            if is_safe_identifier(&camel) {
                format!("visible: {camel}")
            } else {
                "visible: false".to_string()
            }
        }
        LayoutPropValue::Keyword(k) if k == "true" || k == "false" => {
            format!("visible: {k}")
        }
        // A string/number/emit-ref isn't a meaningful boolean source.
        // Default to hidden — the safe shape.
        _ => "visible: false".to_string(),
    })
}

/// Build the `text: ...` line that goes inside the synthesised title
/// `Text` element for a `HostDialog`. Mirrors `build_text_attribute`
/// but reads from `title` instead of `content`. Returns `None` when
/// the dialog has no `title:` prop.
fn build_dialog_title_text_line(node: &LayoutNode) -> Option<String> {
    let prop = node.props.iter().find(|p| p.name == "title")?;
    Some(match &prop.value {
        LayoutPropValue::String(s) => format!("text: \"{}\"", escape_qml_string(s)),
        LayoutPropValue::SlotRef(s) => {
            let camel = to_camel_case_first_lower(s);
            if is_safe_identifier(&camel) {
                format!("text: {camel}")
            } else {
                "text: \"\"".to_string()
            }
        }
        LayoutPropValue::Keyword(k) => format!("text: \"{k}\""),
        LayoutPropValue::Number(n) => format!("text: \"{n}\""),
        LayoutPropValue::EmitRef(_) => "text: \"\"".to_string(),
        // U29-G3 expression — same treatment as other build_*_attribute fns.
        LayoutPropValue::Expr(_) => "text: \"\"".to_string(),
    })
}

/// True iff any node in the layout tree lowers to a `QtQuick.Controls`
/// element. Today: `HostInput`/single-line legacy `Input` with
/// `placeholder` → `TextField`, multiline legacy `Input` → `TextArea`,
/// `HostButton` → `Button`, `HostScroll` → `ScrollView`,
/// `HostDialog` → `Popup`, `HostCheckbox` → `CheckBox`,
/// `HostRadio` → `RadioButton`, `HostTooltip` → `ToolTip` attached
/// property, `HostNumberInput` → `TextField`, `Icon` → `BusyIndicator` or
/// `Label`. `HostLink` is intentionally
/// NOT here because it lowers to a plain `Text` element with rich-
/// text + onLinkActivated, not a QtQuick.Controls widget.
/// Walks the whole component tree tallying how many `HostRadio` nodes
/// share each literal `group: "..."` value (`#13007`). A `slot:`-bound
/// group can't be bucketed at compile time and is never counted here.
fn collect_radio_group_counts(node: &LayoutNode, counts: &mut HashMap<String, usize>) {
    if node.tag == "HostRadio" {
        if let Some(g) = find_string_prop(node, "group") {
            *counts.entry(g.to_string()).or_insert(0) += 1;
        }
    }
    for child in &node.children {
        collect_radio_group_counts(child, counts);
    }
}

/// The set of literal `group:` values that get real `ButtonGroup`
/// wiring anywhere in this component (`#13007`) — i.e. every key with
/// 2+ members per [`collect_radio_group_counts`]. Package capability
/// analysis calls this so strict-profile reporting cannot drift from
/// `emit_host_radio_qml`'s actual lowering.
pub fn radio_groups_with_native_semantics(root: &LayoutNode) -> HashSet<String> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    collect_radio_group_counts(root, &mut counts);
    counts
        .into_iter()
        .filter(|(_, count)| *count >= 2)
        .map(|(group, _)| group)
        .collect()
}

/// A stable, valid QML object id for a literal radio `group:` value —
/// non-identifier characters become `_`, and a `g_` prefix guarantees a
/// leading letter even when the raw value starts with a digit.
fn qml_radio_group_id(value: &str) -> String {
    let mut id = String::with_capacity(value.len() + 2);
    id.push_str("g_");
    for c in value.chars() {
        id.push(if c.is_ascii_alphanumeric() { c } else { '_' });
    }
    id
}

fn tree_needs_controls_import(node: &LayoutNode) -> bool {
    if node.tag == "HostTable" && host_table_has_native_semantics(node) {
        return true;
    }
    // `TextArea` (multiline) and `TextField` (placeholder) both live in
    // QtQuick.Controls; a bare `TextInput` does not. Both primitives take
    // `multiline` (#15930), and a `TextArea` without its import is a QML
    // load error, not a degraded field.
    if matches!(node.tag.as_str(), "Input" | "HostInput")
        && (find_keyword_prop(node, "multiline") == Some("true")
            || node.props.iter().any(|p| p.name == "placeholder"))
    {
        return true;
    }
    matches!(
        node.tag.as_str(),
        "HostButton"
            | "HostScroll"
            | "HostDialog"
            | "HostCheckbox"
            | "HostRadio"
            | "HostTooltip"
            | "HostNumberInput"
            | "HostNavigationSplit"
            | "Icon"
    ) || node.children.iter().any(tree_needs_controls_import)
}

/// UI39/UI40: does this tree contain a `Path` whose `kind` needs
/// `QtQuick.Shapes` (`line`/`curve`/`arc` — `circle` lowers to a plain
/// `Rectangle` and needs no import), or a `HostProgressRing` (which always
/// lowers to a hand-drawn `Shape`/`ShapePath`/`PathAngleArc` arc — #13176)?
/// A `Path` with a missing/unrecognized `kind` is not matched here —
/// `emit_path_qml` reports that as a clear error at emission time
/// regardless of what this predicate decides about the import line.
fn tree_needs_shapes_import(node: &LayoutNode) -> bool {
    (node.tag == "Path"
        && matches!(
            find_keyword_prop(node, "kind"),
            Some("line") | Some("curve") | Some("arc")
        ))
        || node.tag == "HostProgressRing"
        || node.children.iter().any(tree_needs_shapes_import)
}

/// The exact dynamic table shape emitted by the reusable Mosaic Grid package.
///
/// Keeping this structural match conservative is important: the artifact
/// builder uses the same predicate to decide whether Qt has native table
/// semantics, so an unsupported author-defined HostTable must retain its
/// accessibility degradation instead of silently clearing it.
struct QtNativeTableShape<'a> {
    header_collection: String,
    header_alias: String,
    header_index: String,
    header_cell: &'a LayoutNode,
    row_collection: String,
    row_alias: String,
    row_index: String,
    cell_alias: String,
    cell_index: String,
    body_cell: &'a LayoutNode,
}

fn qml_table_collection_expr(node: &LayoutNode) -> Option<String> {
    let value = &node.props.iter().find(|prop| prop.name == "each")?.value;
    match value {
        LayoutPropValue::SlotRef(slot) | LayoutPropValue::Keyword(slot) => {
            let identifier = to_camel_case_first_lower(slot);
            is_safe_identifier(&identifier).then_some(identifier)
        }
        LayoutPropValue::Expr(expression) => Some(format!("({})", expression.trim())),
        LayoutPropValue::String(_) | LayoutPropValue::Number(_) | LayoutPropValue::EmitRef(_) => {
            None
        }
    }
}

fn qml_table_binding(node: &LayoutNode, prop: &str) -> Option<String> {
    let identifier = to_camel_case_first_lower(find_keyword_prop(node, prop)?);
    is_safe_identifier(&identifier).then_some(identifier)
}

fn qt_native_table_shape(host_table: &LayoutNode) -> Option<QtNativeTableShape<'_>> {
    if host_table.tag != "HostTable"
        || host_table.children.iter().any(|child| {
            !matches!(
                child.tag.as_str(),
                "HostTableColGroup" | "HostTableHead" | "HostTableBody"
            )
        })
    {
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
    let [header_cells] = header_row.children.as_slice() else {
        return None;
    };
    let [header_cell] = header_cells.children.as_slice() else {
        return None;
    };
    let [body_rows] = body.children.as_slice() else {
        return None;
    };
    let [body_row] = body_rows.children.as_slice() else {
        return None;
    };
    let [body_cells] = body_row.children.as_slice() else {
        return None;
    };
    let [body_cell] = body_cells.children.as_slice() else {
        return None;
    };

    if header_row.tag != "Row"
        || header_cells.tag != "For"
        || header_cell.tag != "Box"
        || body_rows.tag != "For"
        || body_row.tag != "Row"
        || body_cells.tag != "For"
        || body_cell.tag != "Box"
        || layout_contains_tag(header_cell, "HostTable")
        || layout_contains_tag(body_cell, "HostTable")
    {
        return None;
    }

    let header_collection = qml_table_collection_expr(header_cells)?;
    let header_alias = qml_table_binding(header_cells, "as")?;
    let header_index = qml_table_binding(header_cells, "index")?;
    let row_collection = qml_table_collection_expr(body_rows)?;
    let row_alias = qml_table_binding(body_rows, "as")?;
    let row_index = qml_table_binding(body_rows, "index")?;
    let cell_alias = qml_table_binding(body_cells, "as")?;
    let cell_index = qml_table_binding(body_cells, "index")?;

    // The inner loop must iterate the outer row. A different collection may
    // look similar but cannot be represented by the generated 2-D model.
    let inner_collection = qml_table_collection_expr(body_cells)?;
    if inner_collection != row_alias {
        return None;
    }

    let delegate_bindings = [
        header_alias.as_str(),
        header_index.as_str(),
        row_index.as_str(),
        cell_alias.as_str(),
        cell_index.as_str(),
    ];
    if delegate_bindings.iter().any(|binding| {
        matches!(
            *binding,
            "row" | "column" | "display" | "model" | "modelData" | "nativeModel" | "mosaicRoot"
        )
    }) || matches!(
        row_alias.as_str(),
        "column" | "display" | "model" | "modelData" | "nativeModel" | "mosaicRoot"
    ) {
        return None;
    }

    Some(QtNativeTableShape {
        header_collection,
        header_alias,
        header_index,
        header_cell,
        row_collection,
        row_alias,
        row_index,
        cell_alias,
        cell_index,
        body_cell,
    })
}

/// Returns whether Qt can lower this HostTable to a real TableView backed by
/// QAbstractTableModel. Package capability analysis calls this same predicate.
pub fn host_table_has_native_semantics(host_table: &LayoutNode) -> bool {
    qt_native_table_shape(host_table).is_some()
}

fn count_native_table_models(node: &LayoutNode) -> usize {
    usize::from(node.tag == "HostTable" && host_table_has_native_semantics(node))
        + node
            .children
            .iter()
            .map(count_native_table_models)
            .sum::<usize>()
}

fn emit_table_direction_qml(out: &mut String, node: &LayoutNode, pad: &str) {
    if let Some(slot) = find_slot_ref_prop(node, "dir") {
        let camel = to_camel_case_first_lower(slot);
        if is_safe_identifier(&camel) {
            writeln!(out, "{pad}LayoutMirroring.enabled: {camel}").unwrap();
            writeln!(out, "{pad}LayoutMirroring.childrenInherit: true").unwrap();
        }
    } else if let Some(kw) = find_keyword_prop(node, "dir") {
        match kw {
            "rtl" => {
                writeln!(out, "{pad}LayoutMirroring.enabled: true").unwrap();
                writeln!(out, "{pad}LayoutMirroring.childrenInherit: true").unwrap();
            }
            "ltr" => {
                writeln!(out, "{pad}LayoutMirroring.enabled: false").unwrap();
            }
            "auto" => {}
            _ => {}
        }
    }
}

fn qml_table_payload_expr(node: &LayoutNode, name: &str) -> Option<String> {
    let value = &node.props.iter().find(|prop| prop.name == name)?.value;
    match value {
        LayoutPropValue::SlotRef(slot) | LayoutPropValue::Keyword(slot) => {
            let identifier = to_camel_case_first_lower(slot);
            is_safe_identifier(&identifier).then_some(identifier)
        }
        LayoutPropValue::Expr(expression) => Some(format!("({})", expression.trim())),
        LayoutPropValue::String(value) => Some(format!("\"{}\"", escape_qml_string(value))),
        LayoutPropValue::Number(value) => Some(value.to_string()),
        LayoutPropValue::EmitRef(_) => None,
    }
}

fn qml_table_cell_activation(
    node: &LayoutNode,
    ctx: &EmitCtx,
) -> Result<Option<String>, PipelineEmitError> {
    let Some(emit_name) =
        find_emit_ref_prop(node, "onClick").or_else(|| find_emit_ref_prop(node, "onTap"))
    else {
        return Ok(None);
    };
    let Some(emit) = ctx.emits.iter().find(|emit| emit.name == emit_name) else {
        return Ok(None);
    };
    let mut args = Vec::with_capacity(emit.params.len());
    for param in &emit.params {
        let Some(value) = qml_table_payload_expr(node, &param.name) else {
            return Ok(None);
        };
        args.push(value);
    }
    Ok(Some(format!(
        "{}({})",
        qml_signal_name(emit_name, ctx.signal_names)?,
        args.join(", ")
    )))
}

fn emit_native_host_table_qml(
    node: &LayoutNode,
    shape: QtNativeTableShape<'_>,
    depth: usize,
    ctx: &EmitCtx,
) -> Result<String, PipelineEmitError> {
    let table_index = ctx.next_table_id.get();
    ctx.next_table_id.set(table_index + 1);
    let table_id = format!("mosaicTable{table_index}");
    let view_id = format!("mosaicTableView{table_index}");
    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let nested = "    ".repeat(depth + 2);
    let delegate = "    ".repeat(depth + 3);
    let delegate_inner = "    ".repeat(depth + 4);
    let component_inner = "    ".repeat(depth + 5);
    let width_slot = discover_col_widths_slot(node);
    let width_expr = width_slot
        .as_deref()
        .map(|slot| format!("({slot}.length > column && Number({slot}[column]) > 0 ? Number({slot}[column]) : 120)"))
        .unwrap_or_else(|| "120".to_string());

    let inherited = match &node.part_name {
        Some(part) => {
            let sheet: &[StyleProp] = ctx
                .part_styles
                .get(part)
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            InheritedStyle {
                background: style_prop(sheet, "background")
                    .or_else(|| style_prop(sheet, "background-color"))
                    .and_then(qml_hex_color_or_none),
                color: style_prop(sheet, "color").and_then(qml_hex_color_or_none),
                font_family_mono: style_prop(sheet, "font-family")
                    .map(|v| v.trim() == "monospace")
                    .unwrap_or(false),
                font_pixel_size: style_prop(sheet, "font-size").and_then(qml_font_pixel_size),
                font_binding: None,
            }
        }
        None => ctx.inherited.clone(),
    };
    let mut inherited = inherited;
    inherited.font_binding = font_size_prop(node).cloned().or(inherited.font_binding);
    let table_ctx = EmitCtx {
        col_widths_slot: width_slot,
        inherited,
        ..ctx.clone()
    };
    let body_activation = qml_table_cell_activation(shape.body_cell, ctx)?;

    let mut out = String::new();
    writeln!(out, "{pad}ColumnLayout {{").unwrap();
    writeln!(out, "{inner}id: {table_id}").unwrap();
    writeln!(out, "{inner}spacing: 0").unwrap();
    writeln!(out, "{inner}Layout.fillWidth: true").unwrap();
    writeln!(out, "{inner}property var nativeModel: mosaicRoot.mosaicNativeTableModels.length > {table_index} ? mosaicRoot.mosaicNativeTableModels[{table_index}] : null").unwrap();
    emit_table_direction_qml(&mut out, node, &inner);
    writeln!(out, "{inner}Binding {{").unwrap();
    writeln!(out, "{nested}target: {table_id}.nativeModel").unwrap();
    writeln!(out, "{nested}property: \"headers\"").unwrap();
    writeln!(out, "{nested}value: {}", shape.header_collection).unwrap();
    writeln!(out, "{nested}when: {table_id}.nativeModel !== null").unwrap();
    writeln!(out, "{inner}}}").unwrap();
    writeln!(out, "{inner}Binding {{").unwrap();
    writeln!(out, "{nested}target: {table_id}.nativeModel").unwrap();
    writeln!(out, "{nested}property: \"rows\"").unwrap();
    writeln!(out, "{nested}value: {}", shape.row_collection).unwrap();
    writeln!(out, "{nested}when: {table_id}.nativeModel !== null").unwrap();
    writeln!(out, "{inner}}}").unwrap();

    writeln!(out, "{inner}Loader {{").unwrap();
    writeln!(out, "{nested}Layout.fillWidth: true").unwrap();
    writeln!(out, "{nested}active: {table_id}.nativeModel !== null").unwrap();
    writeln!(out, "{nested}sourceComponent: Component {{").unwrap();
    writeln!(out, "{delegate}ColumnLayout {{").unwrap();
    writeln!(out, "{delegate_inner}spacing: 0").unwrap();
    writeln!(out, "{delegate_inner}HorizontalHeaderView {{").unwrap();
    writeln!(out, "{component_inner}Layout.fillWidth: true").unwrap();
    writeln!(out, "{component_inner}syncView: {view_id}").unwrap();
    writeln!(out, "{component_inner}delegate: Item {{").unwrap();
    writeln!(out, "{component_inner}    required property int column").unwrap();
    writeln!(out, "{component_inner}    required property var display").unwrap();
    writeln!(
        out,
        "{component_inner}    property var {}: display",
        shape.header_alias
    )
    .unwrap();
    writeln!(
        out,
        "{component_inner}    property int {}: column",
        shape.header_index
    )
    .unwrap();
    writeln!(out, "{component_inner}    implicitWidth: {width_expr}").unwrap();
    writeln!(
        out,
        "{component_inner}    implicitHeight: Math.max(36, childrenRect.height)"
    )
    .unwrap();
    writeln!(
        out,
        "{component_inner}    Accessible.role: Accessible.ColumnHeader"
    )
    .unwrap();
    writeln!(out, "{component_inner}    Accessible.name: String(display)").unwrap();
    out.push_str(&emit_qml_tree(
        shape.header_cell,
        depth + 6,
        &table_ctx.with_for(shape.header_alias.clone(), Some(shape.header_index.clone())),
    )?);
    writeln!(out, "{component_inner}}}").unwrap();
    writeln!(out, "{delegate_inner}}}").unwrap();
    writeln!(out, "{delegate_inner}TableView {{").unwrap();
    writeln!(out, "{component_inner}id: {view_id}").unwrap();
    writeln!(out, "{component_inner}Layout.fillWidth: true").unwrap();
    writeln!(
        out,
        "{component_inner}implicitHeight: Math.max(36, {}.length * 36)",
        shape.row_collection
    )
    .unwrap();
    writeln!(out, "{component_inner}clip: true").unwrap();
    writeln!(
        out,
        "{component_inner}boundsBehavior: Flickable.StopAtBounds"
    )
    .unwrap();
    writeln!(out, "{component_inner}keyNavigationEnabled: true").unwrap();
    writeln!(out, "{component_inner}model: {table_id}.nativeModel").unwrap();
    writeln!(
        out,
        "{component_inner}columnWidthProvider: function(column) {{ return {width_expr}; }}"
    )
    .unwrap();
    writeln!(out, "{component_inner}Accessible.role: Accessible.Table").unwrap();
    writeln!(out, "{component_inner}delegate: Item {{").unwrap();
    writeln!(out, "{component_inner}    required property int row").unwrap();
    writeln!(out, "{component_inner}    required property int column").unwrap();
    writeln!(out, "{component_inner}    required property var display").unwrap();
    if shape.row_alias != "row" {
        writeln!(
            out,
            "{component_inner}    property var {}: {}[row]",
            shape.row_alias, shape.row_collection
        )
        .unwrap();
    }
    writeln!(
        out,
        "{component_inner}    property int {}: row",
        shape.row_index
    )
    .unwrap();
    writeln!(
        out,
        "{component_inner}    property var {}: display",
        shape.cell_alias
    )
    .unwrap();
    writeln!(
        out,
        "{component_inner}    property int {}: column",
        shape.cell_index
    )
    .unwrap();
    writeln!(
        out,
        "{component_inner}    implicitWidth: {view_id}.columnWidthProvider(column)"
    )
    .unwrap();
    writeln!(
        out,
        "{component_inner}    implicitHeight: Math.max(36, childrenRect.height)"
    )
    .unwrap();
    writeln!(out, "{component_inner}    activeFocusOnTab: true").unwrap();
    writeln!(out, "{component_inner}    Accessible.role: Accessible.Cell").unwrap();
    writeln!(out, "{component_inner}    Accessible.name: String(display)").unwrap();
    writeln!(out, "{component_inner}    Accessible.focusable: true").unwrap();
    if let Some(activation) = &body_activation {
        writeln!(
            out,
            "{component_inner}    Accessible.onPressAction: {{ {activation} }}"
        )
        .unwrap();
        writeln!(
            out,
            "{component_inner}    Keys.onReturnPressed: function(event) {{ {activation}; event.accepted = true }}"
        )
        .unwrap();
        writeln!(
            out,
            "{component_inner}    Keys.onEnterPressed: function(event) {{ {activation}; event.accepted = true }}"
        )
        .unwrap();
        writeln!(
            out,
            "{component_inner}    Keys.onSpacePressed: function(event) {{ {activation}; event.accepted = true }}"
        )
        .unwrap();
        writeln!(out, "{component_inner}    TapHandler {{").unwrap();
        writeln!(
            out,
            "{component_inner}        onTapped: {{ parent.forceActiveFocus(); {activation} }}"
        )
        .unwrap();
        writeln!(out, "{component_inner}    }}").unwrap();
    }
    let body_ctx = table_ctx
        .with_for(shape.row_alias.clone(), Some(shape.row_index.clone()))
        .with_for(shape.cell_alias.clone(), Some(shape.cell_index.clone()));
    out.push_str(&emit_qml_tree(shape.body_cell, depth + 6, &body_ctx)?);
    writeln!(out, "{component_inner}}}").unwrap();
    writeln!(out, "{delegate_inner}}}").unwrap();
    writeln!(out, "{delegate}}}").unwrap();
    writeln!(out, "{nested}}}").unwrap();
    writeln!(out, "{inner}}}").unwrap();

    // A component-only QML preview has no C++ shell and therefore no model.
    // Keep the established structural rendering available in that environment.
    writeln!(out, "{inner}Loader {{").unwrap();
    writeln!(out, "{nested}Layout.fillWidth: true").unwrap();
    writeln!(out, "{nested}active: {table_id}.nativeModel === null").unwrap();
    writeln!(out, "{nested}sourceComponent: Component {{").unwrap();
    out.push_str(&emit_host_table_fallback_qml(node, depth + 3, ctx)?);
    writeln!(out, "{nested}}}").unwrap();
    writeln!(out, "{inner}}}").unwrap();
    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

/// Lower a `HostTable` node to a QML `ColumnLayout` of `RowLayout` rows.
///
/// ## Lowering strategy (first cut)
///
/// QtQuick has a real, data-driven `TableView` element backed by a
/// `QAbstractTableModel` (or the lighter `Qt.labs.qmlmodels.TableModel`).
/// That is the *correct* long-term lowering for `HostTable`, but it
/// requires:
///
/// 1. A model object exposed from the host side (or a QML
///    `TableModel { TableModelColumn { ... } ... }` declaration).
/// 2. A `DelegateChooser` or per-column delegate to render each cell.
/// 3. Pluming `For`/slot data through that model.
///
/// None of those exist yet in this backend — `For` itself is still
/// deferred to U29-G2. So for this first cut we lower `HostTable` to a
/// structural shape made of layout primitives only:
///
/// ```qml
/// ColumnLayout {
///   spacing: 0
///   // HostTableHead — each Row becomes a RowLayout of bold Texts
///   RowLayout { Text { text: "A"; font.bold: true } }
///   Rectangle { Layout.fillWidth: true; height: 1; color: "#888" }
///   // HostTableBody — Rows become plain RowLayouts
///   RowLayout { Text { text: "1" } Text { text: "2" } }
///   // HostTableFoot — same shape as body, preceded by a divider
/// }
/// ```
///
/// The TODO/follow-up: emit a real `TableView` + `TableModel` once the
/// pipeline can synthesise the model from a `For`-bound slot.
///
/// ## Sub-tag handling
///
/// | sub-tag             | output                                                       |
/// |---|---|
/// | `HostTableHead`     | RowLayout(s); descendant `Text` nodes get `font.bold: true`  |
/// | `HostTableBody`     | RowLayout(s) per `Row` child                                 |
/// | `HostTableFoot`     | RowLayout(s) preceded by a divider Rectangle                 |
/// | `HostTableColGroup` | Ignored — no QML analog. Emitted as a `// ColGroup …` comment |
/// | (any other child)   | Walked normally (so a stray `Text` inside `HostTable` works) |
///
/// `part_name` on the `HostTable` itself is *currently* not consumed —
/// styling integration for table parts is a follow-up. Tests assert
/// that its presence does not break emission.
fn emit_host_table_qml(
    node: &LayoutNode,
    depth: usize,
    ctx: &EmitCtx,
) -> Result<String, PipelineEmitError> {
    if let Some(shape) = qt_native_table_shape(node) {
        return emit_native_host_table_qml(node, shape, depth, ctx);
    }
    emit_host_table_fallback_qml(node, depth, ctx)
}

fn emit_host_table_fallback_qml(
    node: &LayoutNode,
    depth: usize,
    ctx: &EmitCtx,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner_pad = "    ".repeat(depth + 1);
    let mut out = String::new();

    // Discover the host's column-widths slot from a nested
    // `HostTableColGroup` (UI31 §3.2 shape). When present, every styled
    // cell inside this table threads `columnWidths[<index>]` into its
    // `Layout.preferredWidth` so columns are fixed-width rather than
    // auto-sizing to content. `None` preserves the prior auto-sized
    // behaviour. The discovered slot lives on a child context so the
    // whole table sub-tree sees it.
    // Cascade the table's own part (`sheet`) styling down to cells: a
    // cell whose own `.msl` part omits background / color / font falls
    // back to these so it reads against the sheet's surface, matching
    // CSS inheritance on the other backends.
    let inherited = match &node.part_name {
        Some(part) => {
            let sheet: &[StyleProp] = ctx
                .part_styles
                .get(part)
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            InheritedStyle {
                background: style_prop(sheet, "background")
                    .or_else(|| style_prop(sheet, "background-color"))
                    .and_then(qml_hex_color_or_none),
                color: style_prop(sheet, "color").and_then(qml_hex_color_or_none),
                font_family_mono: style_prop(sheet, "font-family")
                    .map(|v| v.trim() == "monospace")
                    .unwrap_or(false),
                font_pixel_size: style_prop(sheet, "font-size").and_then(qml_font_pixel_size),
                font_binding: None,
            }
        }
        None => ctx.inherited.clone(),
    };
    let mut inherited = inherited;
    inherited.font_binding = font_size_prop(node).cloned().or(inherited.font_binding);
    let table_ctx = EmitCtx {
        col_widths_slot: discover_col_widths_slot(node),
        inherited,
        ..ctx.clone()
    };
    let ctx = &table_ctx;

    writeln!(out, "{pad}ColumnLayout {{").unwrap();
    writeln!(out, "{inner_pad}spacing: 0").unwrap();

    // UI31 §3.2 RTL contract. QML's `LayoutMirroring` attached
    // property is the canonical RTL knob: `enabled: true` flips
    // column order (so the first child appears on the right), and
    // `childrenInherit: true` propagates the flip down the
    // ColumnLayout's `RowLayout` rows so cell order matches.
    //
    // Three accepted shapes (mirrors the React/HTML/Webcomp/Flutter
    // backends shipped in #4143, #4156, #4162, #4166):
    //
    // | Source                 | Emits                                                      |
    // |------------------------|------------------------------------------------------------|
    // | `dir: rtl`             | `LayoutMirroring.enabled: true` + `.childrenInherit: true` |
    // | `dir: ltr`             | `LayoutMirroring.enabled: false`                           |
    // | `dir: auto`            | (nothing — inherit from ancestor; Qt has no auto)          |
    // | `dir: slot: layoutDir` | `LayoutMirroring.enabled: layoutDir` (slot must be bool)   |
    // | unknown keyword        | (nothing — drops silently per allow-list security gate)    |
    //
    // The allow-list (`ltr` / `rtl` / `auto`) is the security gate:
    // an attacker-controlled keyword cannot break out of the QML
    // attribute position because it never reaches the format string.
    // Slot refs run through `is_safe_identifier` so the binding
    // identifier stays syntactically clean QML.
    emit_table_direction_qml(&mut out, node, &inner_pad);

    // Track whether we've already emitted the head→body divider. The
    // divider sits between head and the first non-head section (body or
    // foot); we also emit one before `HostTableFoot` so foot is visually
    // separated from body. The simple rule that matches the spec sketch:
    //   - emit a divider after a head section finishes;
    //   - emit a divider before each foot section.
    for child in &node.children {
        match child.tag.as_str() {
            "HostTableHead" => {
                emit_table_section_rows(&mut out, child, depth + 1, /* bold = */ true, ctx)?;
                // Divider after the head: a 1px Rectangle.
                writeln!(out, "{inner_pad}Rectangle {{").unwrap();
                writeln!(out, "{inner_pad}    Layout.fillWidth: true").unwrap();
                writeln!(out, "{inner_pad}    height: 1").unwrap();
                writeln!(out, "{inner_pad}    color: \"#888\"").unwrap();
                writeln!(out, "{inner_pad}}}").unwrap();
            }
            "HostTableBody" => {
                emit_table_section_rows(&mut out, child, depth + 1, /* bold = */ false, ctx)?;
            }
            "HostTableFoot" => {
                // Foot is preceded by a divider so it visually separates
                // from the body. Mirrors a typical `<tfoot>` border.
                writeln!(out, "{inner_pad}Rectangle {{").unwrap();
                writeln!(out, "{inner_pad}    Layout.fillWidth: true").unwrap();
                writeln!(out, "{inner_pad}    height: 1").unwrap();
                writeln!(out, "{inner_pad}    color: \"#888\"").unwrap();
                writeln!(out, "{inner_pad}}}").unwrap();
                emit_table_section_rows(&mut out, child, depth + 1, /* bold = */ false, ctx)?;
            }
            "HostTableColGroup" => {
                // No QML analog. Emit a self-documenting comment so the
                // output is still readable but the construct is visible.
                writeln!(out, "{inner_pad}// HostTableColGroup (no QML analog)").unwrap();
            }
            _ => {
                // Anything else inside `HostTable` is walked as a normal
                // layout child. This preserves the door for future
                // additions (a `For` row, a stray `Text` caption, etc.).
                out.push_str(&emit_qml_tree(child, depth + 1, ctx)?);
            }
        }
    }

    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

/// Emit one section (head / body / foot) of a `HostTable`. Walks the
/// section's `Row` children, emitting each as a `RowLayout { ... }`. Any
/// non-`Row` child inside the section falls back to normal walking; in
/// practice the grammar will constrain sections to `Row` children only.
///
/// When `bold` is true, every descendant `Text` inside an emitted
/// `RowLayout` carries a `font.bold: true` line. The bolding is applied
/// inline here — we generate `RowLayout`s and their `Text` cells
/// directly rather than recursing through `emit_qml_tree` — because the
/// bold flag is a property of the *section*, not of the cell. Cells are
/// shallow leaves in practice (one prop each), so the explicit code is
/// short and clear.
fn emit_table_section_rows(
    out: &mut String,
    section: &LayoutNode,
    depth: usize,
    bold: bool,
    ctx: &EmitCtx,
) -> Result<(), PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let cell_pad = "    ".repeat(depth + 1);

    for row in &section.children {
        if row.tag != "Row" {
            // Non-Row child inside a section — walk it normally and let
            // the general emitter handle it. The grammar should prevent
            // this in real input, but be permissive on the output side.
            out.push_str(&emit_qml_tree(row, depth, ctx)?);
            continue;
        }

        writeln!(out, "{pad}RowLayout {{").unwrap();
        for cell in &row.children {
            if cell.tag == "Text" {
                writeln!(out, "{cell_pad}Text {{").unwrap();
                if let Some(line) = build_text_attribute(cell) {
                    writeln!(out, "{cell_pad}    {line}").unwrap();
                }
                writeln!(out, "{cell_pad}    {QML_PLAIN_TEXT}").unwrap();
                if bold {
                    writeln!(out, "{cell_pad}    font.bold: true").unwrap();
                }
                writeln!(out, "{cell_pad}}}").unwrap();
            } else {
                // Non-Text cell: recurse through the general walker. Bold
                // doesn't propagate here — only `Text` cells get the
                // header treatment in this first cut.
                out.push_str(&emit_qml_tree(cell, depth + 1, ctx)?);
            }
        }
        writeln!(out, "{pad}}}").unwrap();
    }
    Ok(())
}

// =====================================================================
// UI29 meta-primitive emitters — For / If / Else
// =====================================================================

/// Validate a static floor before recording it as supported geometry.
fn static_delegate_min_width(props: &[StyleProp], layers: &[StateLayer<'_>]) -> Option<String> {
    // Do not record flex-shrink as generally supported: this only prevents
    // a fixed-width container (or its extra For wrapper) from shrinking.
    let shrink = props.iter().find(|p| p.name == "flex-shrink")?.value.trim().trim_matches('"');
    let conflicts = |p: &StyleProp| matches!(p.name.as_str(),
        "min-width" | "max-width" | "flex" | "flex-basis");
    if shrink != "0" || props.iter().any(conflicts) || layers.iter().any(|layer| layer.props.iter()
        .any(|p| conflicts(p) || matches!(p.name.as_str(), "width" | "flex-shrink"))) {
        return None;
    }
    lowered_style_prop(props, "width", |raw| {
        qml_px_or_none(raw)
            .filter(|value| value.parse::<f64>().is_ok_and(|n| n.is_finite() && n >= 0.0))
    })
}

/// Lower a `For` node to a QML `Repeater { model: ...; delegate: Item
/// { ... } }`.
///
/// ## Prop contract (UI29 §3.1)
///
/// | moslayout prop            | QML output                                                  |
/// |---|---|
/// | `each: slot: <name>`      | `model: <camelName>` — bare-identifier binding              |
/// | `each: <expr>`            | `model: <expr-verbatim>` — passed through to QML            |
/// | `as: <NAME>`              | required `modelData`, re-exported as `<NAME>` on the delegate |
/// | `index: <NAME>` (optional)| required `index`, re-exported as `<NAME>` on the delegate     |
///
/// ## QML repeater shape — and why the delegate is an `Item`
///
/// QML's `Repeater` instantiates its `delegate` once per element in
/// `model`. Inside the delegate, the implicit names `modelData` (the
/// element) and `index` (the position) are in scope. The author wrote
/// `as: row, index: r` though, so we have to re-export those values
/// under the *user-chosen* names. The cleanest way to do that in QML
/// is to declare them as properties on the delegate's root `Item`,
/// which makes them visible to every descendant binding through QML's
/// normal scope rules:
///
/// ```qml
/// Repeater {
///   model: viewportRows
///   delegate: Item {
///     required property var modelData
///     required property int index
///     property var row: modelData
///     property int r: index
///     // any descendant can now refer to `row` or `r` like a slot
///     Text { text: row }
///   }
/// }
/// ```
///
/// The delegate is always an `Item` (not e.g. `RowLayout`) for the same
/// reason the component root is an `Item`: it carries the bindings
/// without taking on layout semantics. Layout primitives that the
/// author wrote as children of the `For` are placed *inside* the
/// delegate `Item`.
///
/// ## What about the iterated slot's type?
///
/// `Repeater` happily accepts a JS array as `model:`. Our slot
/// declarations lower `list<T>` to QML `var`, which is exactly that.
/// We therefore make no attempt to specialise the delegate's
/// `property var <as>` to a typed property — `var` is the right shape.
fn emit_for_qml(
    node: &LayoutNode,
    depth: usize,
    ctx: &EmitCtx,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let delegate_pad = "    ".repeat(depth + 1);
    let prop_pad = "    ".repeat(depth + 2);

    let model_expr = find_each_expression(node).unwrap_or_else(|| "[]".to_string());
    let as_name = find_keyword_prop(node, "as")
        .map(to_camel_case_first_lower)
        .filter(|s| is_safe_identifier(s))
        .unwrap_or_else(|| "item".to_string());
    let index_name = find_keyword_prop(node, "index")
        .map(to_camel_case_first_lower)
        .filter(|s| is_safe_identifier(s));

    let mut out = String::new();
    writeln!(out, "{pad}Repeater {{").unwrap();
    writeln!(out, "{delegate_pad}model: {model_expr}").unwrap();
    writeln!(out, "{delegate_pad}delegate: Item {{").unwrap();
    // `pragma ComponentBehavior: Bound` intentionally prevents delegates from
    // reaching into an outer creation context. Repeater's `modelData` and `index`
    // therefore need to be explicit required delegate properties; Qt supplies them
    // from the model. Without these declarations every non-empty generated `For`
    // fails at runtime even though an empty-model launch looks healthy.
    writeln!(out, "{prop_pad}required property var modelData").unwrap();
    writeln!(out, "{prop_pad}property var {as_name}: modelData").unwrap();
    if let Some(idx) = &index_name {
        writeln!(out, "{prop_pad}required property int index").unwrap();
        writeln!(out, "{prop_pad}property int {idx}: index").unwrap();
    }
    // The delegate `Item` carries no intrinsic size, but it IS a layout
    // child of the enclosing `RowLayout` / `ColumnLayout`. Without a size
    // the whole row collapses to nothing (the original "black smudge"
    // bug). Size the delegate to its children so a fixed-size styled cell
    // `Rectangle` (which sets `implicitWidth` / `implicitHeight`) drives
    // the delegate's size, which the enclosing layout then honours.
    // `childrenRect` is loop-safe here because our children size via
    // `implicitWidth/Height`, not by anchoring back to this parent.
    writeln!(out, "{prop_pad}implicitWidth: childrenRect.width").unwrap();
    writeln!(out, "{prop_pad}implicitHeight: childrenRect.height").unwrap();

    // This wrapper is the enclosing layout's direct child. Preserve a lone
    // container's authored width + non-shrink intent here, where the parent
    // actually negotiates geometry. General flex lowering remains unsupported.
    if let [child] = node.children.as_slice() {
        if matches!(child.tag.as_str(), "Row" | "Column" | "Box") {
            if let Some(props) = part_style_props(child, ctx) {
                let layers = child.part_name.as_deref()
                    .map(|part| collect_state_layers(child, part, ctx.part_styles))
                    .unwrap_or_default();
                if let Some(width) = static_delegate_min_width(props, &layers) {
                    writeln!(out, "{prop_pad}Layout.minimumWidth: {width}").unwrap();
                }
            }
        }
    }

    // Children of the `For` go inside the delegate Item. We use the
    // shared children walker so nested `If`/`Else` and `For` inside the
    // loop body work without special-casing.
    //
    // The loop's `index:` binding (e.g. `c` for the inner body loop, `ch`
    // for the header loop) becomes the nearest-enclosing index for any
    // styled cell `Box` beneath it — that index drives the cell's
    // `Layout.preferredWidth: columnWidths[<index>]` column-width thread.
    // `with_for` keeps the existing index when this For has none, so a
    // styled cell still sees the closest indexed ancestor.
    let child_ctx = ctx.with_for(as_name.clone(), index_name.clone());
    out.push_str(&emit_qml_children(
        &node.children,
        depth + 2,
        false,
        &child_ctx,
    )?);

    writeln!(out, "{delegate_pad}}}").unwrap();
    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

/// Lower an `If` (with an optional paired `Else` sibling) to one or two
/// QML `Loader` elements.
///
/// ## Lowering (UI29 §3.2)
///
/// ```qml
/// // If only:
/// Loader {
///   active: <cond>
///   sourceComponent: Component { <then-children> }
/// }
///
/// // If + Else:
/// Loader {
///   active: <cond>
///   sourceComponent: Component { <then-children> }
/// }
/// Loader {
///   active: !<cond>
///   sourceComponent: Component { <else-children> }
/// }
/// ```
///
/// ## Why `Loader`+`Component` rather than a single conditional
///
/// QML has no view-builder `if`/`else` syntax. The idiomatic
/// shape for conditional instantiation is `Loader`, which builds and
/// destroys its `sourceComponent` based on `active`. Two `Loader`s with
/// inverted `active` predicates is the natural way to express
/// `if cond { A } else { B }` — only one branch is live at a time, and
/// the `Component { ... }` wrapper provides the lazy instantiation that
/// `Loader` expects.
///
/// ## `Component` body shape
///
/// A `Component { ... }` must wrap a single top-level QML element. When
/// the `If` body contains exactly one child we emit that child
/// directly. An empty body is an `Item { }`, and a body of several
/// children is a layout chosen by `host`, where the `Loader`s sit (see
/// [`emit_branch_body`]).
fn emit_if_qml(
    if_node: &LayoutNode,
    else_node: Option<&LayoutNode>,
    depth: usize,
    host: BranchHost<'_>,
    ctx: &EmitCtx,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner_pad = "    ".repeat(depth + 1);

    let cond_expr = find_when_expression(if_node).unwrap_or_else(|| "false".to_string());
    let neg_cond = negate_qml_condition(&cond_expr);

    // When the If/Else sits as the direct body of a styled cell
    // `Rectangle`, each `Loader` must fill the cell so the loaded view
    // (TextInput / Text) gets the cell's full fixed size. The flag is
    // consumed here and NOT propagated into the branch bodies (those
    // children fill their own Loader, which `cell_text_style_lines`
    // already handles via `anchors.fill: parent`).
    let fill = ctx.cell_fill_children;
    let body_ctx = EmitCtx {
        cell_fill_children: false,
        ..ctx.clone()
    };

    let mut out = String::new();

    // The `If` branch — always emitted.
    writeln!(out, "{pad}Loader {{").unwrap();
    if fill {
        writeln!(out, "{inner_pad}anchors.fill: parent").unwrap();
    }
    writeln!(out, "{inner_pad}active: {cond_expr}").unwrap();
    writeln!(out, "{inner_pad}sourceComponent: Component {{").unwrap();
    out.push_str(&emit_branch_body(
        &if_node.children,
        depth + 2,
        host,
        &body_ctx,
    )?);
    writeln!(out, "{inner_pad}}}").unwrap();
    writeln!(out, "{pad}}}").unwrap();

    // The `Else` branch — only emitted when an `Else` sibling was paired.
    if let Some(else_n) = else_node {
        writeln!(out, "{pad}Loader {{").unwrap();
        if fill {
            writeln!(out, "{inner_pad}anchors.fill: parent").unwrap();
        }
        writeln!(out, "{inner_pad}active: {neg_cond}").unwrap();
        writeln!(out, "{inner_pad}sourceComponent: Component {{").unwrap();
        out.push_str(&emit_branch_body(
            &else_n.children,
            depth + 2,
            host,
            &body_ctx,
        )?);
        writeln!(out, "{inner_pad}}}").unwrap();
        writeln!(out, "{pad}}}").unwrap();
    }

    Ok(out)
}

/// Emit the body of an `If`/`Else` branch, suitable for wrapping in a
/// QML `Component { ... }`.
///
/// `Component` accepts exactly one top-level child. We therefore:
///
/// - `0 children` → an empty `Item { }` (the branch is well-formed but
///   renders nothing — matches the spec's "Else can be omitted; both
///   branches can have empty bodies" wording).
/// - `1 child`    → emit the child directly. The most common shape; no
///   extra wrapper means cleaner output.
/// - `N > 1`      → wrap the N children in one layout (UI21 §2.2, rule 7).
///
/// ## Why a layout, and which one
///
/// The body is what the `Loader` measures: a `Loader` publishes its loaded
/// item's implicit size, and the parent layout sizes the `Loader` from
/// that. This used to be a bare `Item`, and a bare `Item` publishes
/// `0 x 0` whatever it holds. It also piles its children on its origin. So
/// a several-child branch was laid out zero pixels tall, with its children
/// painted on top of each other over whatever came next. TaskApp's view
/// switch (`If timeline … Else { If board … Else … }`) is one, and its
/// whole main view collapsed inside its `ScrollView`.
///
/// A layout publishes the sum of its children's implicit sizes, and it
/// stacks them. CSS lays a branch's children out as if they were the
/// parent's own children, so the body copies the parent:
///
/// ```text
///   host                       body
///   ─────────────────────────  ───────────────────────────────────────
///   RowLayout    (spacing s)   RowLayout    { spacing: s }
///   ColumnLayout (spacing s)   ColumnLayout { spacing: s }
///   Stack                      Item { }   -- unchanged; the Loader
///                                            is anchored to the stack
///   anything else              ColumnLayout { spacing: 0 }   -- block flow
/// ```
///
/// When `s` is absent the parent keeps Qt's default spacing, and the body
/// leaves its own at the same default.
///
/// A body whose only child is one `If` / `Else` pair takes `spacing: 0`
/// whatever the host. Only one of its two `Loader`s is ever live, but an
/// inactive `Loader` is still a visible, zero-size layout item, and a
/// layout puts its spacing next to it all the same. With the host's 14px
/// spacing the pair would carry a 14px gap that belongs to nothing.
///
/// ## What the body's children do not get
///
/// - **Fills.** The body's layout is sized by its `Loader`, to its own
///   implicit size, so it has no surplus to hand out. Its children are
///   walked with `lowers_fills: false`: a `flex-grow` inside a branch is
///   not lowered and stays in the drop report, exactly as it does in a
///   single-child body (rule 3).
/// - **A cell's text fill.** Inside a styled cell, text asks to fill its
///   parent (`anchors.fill: parent`, [`cell_text_style_lines`]). A layout
///   child that anchors is undefined behaviour in Qt, so the fill is
///   dropped here, for the body and everything under it. The cell's
///   colour and font still travel.
fn emit_branch_body(
    children: &[LayoutNode],
    depth: usize,
    host: BranchHost<'_>,
    ctx: &EmitCtx,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    match children.len() {
        0 => return Ok(format!("{pad}Item {{ }}\n")),
        1 => return emit_qml_tree(&children[0], depth, ctx),
        _ => {}
    }
    let (axis, host_spacing) = match host {
        // A Z-overlay: the children are meant to share one origin, and the
        // anchored `Loader` already gives the body the stack's size.
        BranchHost::Stack => {
            let mut out = String::new();
            writeln!(out, "{pad}Item {{").unwrap();
            out.push_str(&emit_qml_children(children, depth + 1, false, ctx)?);
            writeln!(out, "{pad}}}").unwrap();
            return Ok(out);
        }
        BranchHost::Layout(parent) => (parent.axis, parent.spacing.clone()),
        BranchHost::Plain => (MainAxis::Vertical, Some("0".to_string())),
    };
    let lone_pair =
        matches!(children, [first, second] if first.tag == "If" && second.tag == "Else");
    let spacing = if lone_pair {
        Some("0".to_string())
    } else {
        host_spacing
    };
    let body = LayoutParent {
        axis,
        spacing,
        lowers_fills: false,
    };
    let body_ctx = EmitCtx {
        text_style: ctx.text_style.clone().map(|mut text_style| {
            text_style.fill_parent = false;
            text_style
        }),
        ..ctx.clone()
    };

    let mut out = String::new();
    writeln!(out, "{pad}{} {{", axis.layout_element()).unwrap();
    if let Some(spacing) = &body.spacing {
        writeln!(out, "{pad}    spacing: {spacing}").unwrap();
    }
    out.push_str(&emit_qml_children_with_line(
        children,
        depth + 1,
        false,
        None,
        Some(&body),
        &body_ctx,
    )?);
    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

/// Build the QML expression for a `For`'s `each:` prop.
///
/// - `each: slot: foo`  → `Some("foo")` (camelCased identifier, bound
///   to the property declared on the root `Item`).
/// - `each: <expr>`     → `Some(<expr verbatim>)`. The grammar reports
///   the expression as the reconstructed source substring; QML's
///   expression syntax overlaps with JavaScript, so most reasonable
///   bindings pass through unchanged. Names from enclosing `For`
///   bindings resolve at runtime through QML's normal scope lookup.
/// - any other shape    → `None` (the caller falls back to `[]`).
fn find_each_expression(node: &LayoutNode) -> Option<String> {
    let prop = node.props.iter().find(|p| p.name == "each")?;
    match &prop.value {
        LayoutPropValue::SlotRef(s) => {
            let camel = to_camel_case_first_lower(s);
            if is_safe_identifier(&camel) {
                Some(camel)
            } else {
                None
            }
        }
        LayoutPropValue::Expr(text) => Some(text.clone()),
        // UI29 §3.4 — bare NAME that the validator has accepted as an
        // enclosing For-binding. Lower it as the camelCased QML
        // identifier (matches how the outer For's `as:` is itself
        // camelCased and exposed as a delegate property — see
        // `emit_for_qml`).
        LayoutPropValue::Keyword(name) => {
            let camel = to_camel_case_first_lower(name);
            if is_safe_identifier(&camel) {
                Some(camel)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Build the QML expression for an `If`'s `when:` prop. Same shape as
/// [`find_each_expression`] — SlotRef → camelCased identifier, Expr →
/// passed verbatim.
fn find_when_expression(node: &LayoutNode) -> Option<String> {
    let prop = node.props.iter().find(|p| p.name == "when")?;
    match &prop.value {
        LayoutPropValue::SlotRef(s) => {
            let camel = to_camel_case_first_lower(s);
            if is_safe_identifier(&camel) {
                Some(camel)
            } else {
                None
            }
        }
        LayoutPropValue::Expr(text) => Some(text.clone()),
        _ => None,
    }
}

/// Negate a QML boolean expression in a syntactically robust way.
///
/// For a bare identifier or a simple parenthesised expression we can
/// prefix `!`; for anything more complex (an expression with `&&`,
/// `||`, comparison operators, etc.) we wrap in parens first so the
/// negation binds to the whole expression: `!a && b` would otherwise
/// parse as `(!a) && b`, which is the wrong polarity for the else
/// branch.
fn negate_qml_condition(expr: &str) -> String {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return "true".to_string();
    }
    // Bare identifiers and simple member accesses are safe to prefix;
    // everything else gets wrapped in parens.
    let is_simple = trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
    if is_simple {
        format!("!{trimmed}")
    } else {
        format!("!({trimmed})")
    }
}

/// Find a `Keyword`-typed prop on `node` and return the keyword string.
///
/// Used for `as:`/`index:` props on `For`, which the grammar lowers as
/// `Keyword(<name>)` — a bare identifier with no `slot:` prefix.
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

/// Build the `text: ...` attribute for a `HostInput` from its `value` prop.
fn build_value_attribute(node: &LayoutNode) -> Option<String> {
    let prop = node.props.iter().find(|p| p.name == "value")?;
    Some(match &prop.value {
        LayoutPropValue::String(s) => format!("text: \"{}\"", escape_qml_string(s)),
        LayoutPropValue::SlotRef(s) => {
            let camel = to_camel_case_first_lower(s);
            if is_safe_identifier(&camel) {
                format!("text: {camel}")
            } else {
                "text: \"\"".to_string()
            }
        }
        LayoutPropValue::Keyword(k) => format!("text: \"{k}\""),
        LayoutPropValue::Number(n) => format!("text: \"{n}\""),
        LayoutPropValue::EmitRef(_) => "text: \"\"".to_string(),
        // U29-G3 expression + UI29 §3.4 scope (PR #4398) — pass the
        // Expr text verbatim into the `text:` binding. QML evaluates it
        // in the surrounding Repeater delegate's scope, where For-loop
        // bindings live as `property var` declarations. Required by
        // mosaic-pkg-grid v0.2.0's `HostInput ( value: ( v ) )` shape.
        LayoutPropValue::Expr(text) => format!("text: {text}"),
    })
}

/// Build the `readOnly: ...` attribute for a `HostInput` from its
/// `read-only` prop. Accepts a slot ref *or* the keyword literals
/// `true` / `false`.
fn build_read_only_attribute(node: &LayoutNode) -> Option<String> {
    let prop = node.props.iter().find(|p| p.name == "read-only")?;
    Some(match &prop.value {
        LayoutPropValue::SlotRef(s) => {
            let camel = to_camel_case_first_lower(s);
            if is_safe_identifier(&camel) {
                format!("readOnly: {camel}")
            } else {
                "readOnly: false".to_string()
            }
        }
        LayoutPropValue::Keyword(k) if k == "true" || k == "false" => {
            format!("readOnly: {k}")
        }
        // Anything else (a string literal, a number, an emit-ref) is
        // not a meaningful boolean source. Default to non-read-only.
        _ => "readOnly: false".to_string(),
    })
}

/// Build the `placeholderText: ...` attribute for a text field: `HostInput`,
/// the legacy `Input` (as `TextField` or `TextArea`) and `HostNumberInput`.
///
/// | authored form          | QML                                         |
/// |------------------------|---------------------------------------------|
/// | `placeholder : "Text"` | `placeholderText: "Text"` (escaped)         |
/// | `placeholder : 3`      | `placeholderText: "3"`                      |
/// | `placeholder : slot: s`| `placeholderText: s` (camelCased, validated) |
/// | `placeholder : item`   | `placeholderText: item` (a `For` binding)   |
/// | `placeholder : ( e )`  | `placeholderText: ( e )`, verbatim          |
///
/// A slot or binding name that is not a QML identifier is an
/// `UnsafeSlotName` error. Until EM-14 an unsafe name silently became
/// `placeholderText: ""`, and a bare binding name was quoted, so a `For`
/// row's hint showed the binding's own name as text.
fn build_placeholder_text_attribute(
    node: &LayoutNode,
) -> Result<Option<String>, PipelineEmitError> {
    let Some(prop) = node.props.iter().find(|p| p.name == "placeholder") else {
        return Ok(None);
    };
    Ok(Some(match &prop.value {
        LayoutPropValue::String(s) => {
            format!("placeholderText: \"{}\"", escape_qml_string(s))
        }
        LayoutPropValue::SlotRef(name) | LayoutPropValue::Keyword(name) => {
            let camel = to_camel_case_first_lower(name);
            validate_safe_identifier(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
            format!("placeholderText: {camel}")
        }
        LayoutPropValue::Number(n) => format!("placeholderText: \"{n}\""),
        LayoutPropValue::Expr(text) => format!("placeholderText: {text}"),
        LayoutPropValue::EmitRef(_) => "placeholderText: \"\"".to_string(),
    }))
}

/// Build the `text: ...` attribute for a `HostButton` from its `label` prop.
/// Which Controls label a plain-text `contentItem` stands in for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PlainLabelKind {
    /// `Button` — its Basic-style label is an `IconLabel`.
    Button,
    /// `CheckBox` / `RadioButton` — a `CheckLabel` beside the indicator.
    Checkable,
}

/// A `contentItem` that draws a control's **data-bound** label as plain text.
///
/// [`QML_PLAIN_TEXT`] covers `Text`, but a Controls label is not a `Text` we
/// emit: `Button`'s default `contentItem` is an `IconLabel`, and `CheckBox` /
/// `RadioButton` use a `CheckLabel`. Both are `QQuickText` subclasses left at
/// `AutoText` (qtdeclarative `quickcontrols/basic/*.qml`; `QQuickIconLabel`
/// never calls `setTextFormat`). So a slot-bound label — `RecordList`'s row
/// title, a task name on a button — would be interpreted as StyledText, and
/// `<img src="https://…">` would fetch on render.
///
/// The replacement mirrors the Basic style's own label (the style the emitted
/// shell forces): the control's `text`, `font`, and palette colour, centred on
/// a Button, and padded past the indicator on a check control. The control's
/// `text` and `Accessible.*` are untouched, so the accessibility tree and the
/// runtime probes that read `text` see exactly what they did before.
///
/// Literal labels are written by the component author and keep the default
/// label; only `slot:`, keyword and expression labels — application data — get
/// the override. `parent` is the control (Controls reparents `contentItem`),
/// guarded for the moment before that happens.
fn plain_label_content_item(node: &LayoutNode, kind: PlainLabelKind) -> Option<Vec<String>> {
    let prop = node.props.iter().find(|p| p.name == "label")?;
    if !matches!(
        prop.value,
        LayoutPropValue::SlotRef(_) | LayoutPropValue::Keyword(_) | LayoutPropValue::Expr(_)
    ) {
        return None;
    }
    let mut lines = vec![
        "contentItem: Text {".to_string(),
        "    text: parent ? parent.text : \"\"".to_string(),
        format!("    {QML_PLAIN_TEXT}"),
        "    font: parent ? parent.font : Qt.application.font".to_string(),
    ];
    match kind {
        PlainLabelKind::Button => lines.extend([
            "    color: parent ? parent.palette.buttonText : \"black\"".to_string(),
            "    horizontalAlignment: Text.AlignHCenter".to_string(),
            "    verticalAlignment: Text.AlignVCenter".to_string(),
            "    elide: Text.ElideRight".to_string(),
        ]),
        PlainLabelKind::Checkable => lines.extend([
            "    color: parent ? parent.palette.windowText : \"black\"".to_string(),
            "    leftPadding: parent && parent.indicator && !parent.mirrored ? parent.indicator.width + parent.spacing : 0"
                .to_string(),
            "    rightPadding: parent && parent.indicator && parent.mirrored ? parent.indicator.width + parent.spacing : 0"
                .to_string(),
            "    verticalAlignment: Text.AlignVCenter".to_string(),
        ]),
    }
    lines.push("}".to_string());
    Some(lines)
}

fn build_label_attribute(node: &LayoutNode) -> Option<String> {
    let prop = node.props.iter().find(|p| p.name == "label")?;
    Some(match &prop.value {
        LayoutPropValue::String(s) => format!("text: \"{}\"", escape_qml_string(s)),
        LayoutPropValue::SlotRef(s) => {
            let camel = to_camel_case_first_lower(s);
            if is_safe_identifier(&camel) {
                format!("text: {camel}")
            } else {
                "text: \"\"".to_string()
            }
        }
        LayoutPropValue::Keyword(k) => {
            let camel = to_camel_case_first_lower(k);
            if is_safe_identifier(&camel) {
                format!("text: {camel}")
            } else {
                "text: \"\"".to_string()
            }
        }
        LayoutPropValue::Number(n) => format!("text: \"{n}\""),
        LayoutPropValue::EmitRef(_) => "text: \"\"".to_string(),
        // U29-G3 expression — same treatment as build_value_attribute.
        LayoutPropValue::Expr(text) => format!("text: {text}"),
    })
}

/// Build the `enabled: !<x>` attribute for a `HostButton` from its
/// `disabled` prop. The polarity flip happens here (QML uses
/// `enabled`, moslayout uses `disabled`).
fn build_disabled_to_enabled_attribute(node: &LayoutNode) -> Option<String> {
    let prop = node.props.iter().find(|p| p.name == "disabled")?;
    Some(match &prop.value {
        LayoutPropValue::SlotRef(s) => {
            let camel = to_camel_case_first_lower(s);
            if is_safe_identifier(&camel) {
                format!("enabled: !{camel}")
            } else {
                "enabled: true".to_string()
            }
        }
        LayoutPropValue::Keyword(k) if k == "true" || k == "false" => {
            format!("enabled: !{k}")
        }
        _ => "enabled: true".to_string(),
    })
}

/// Find a prop on `node` whose value is a `String` literal.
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

/// Find a prop on `node` whose value is a `SlotRef`. Returns the
/// slot's original (kebab-case) name; caller is responsible for
/// camelCasing via `to_camel_case_first_lower` before interpolation.
///
/// Added in UI29-2 to support the `HostCheckbox.indeterminate` /
/// `HostRadio.group` / `HostRadio.value` slot-typed props; existing
/// emitters inline the match on `LayoutPropValue::SlotRef` so this
/// helper is purely additive.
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

/// Load a host-supplied QML `Component` into a real Qt Quick item. The
/// surrounding Rectangle owns shared MSL sizing/paint; Loader owns the live
/// browser viewport instance and naturally stays empty in generated previews.
fn emit_host_surface_qml(
    node: &LayoutNode,
    depth: usize,
    ctx: &EmitCtx<'_>,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let loader_inner = "    ".repeat(depth + 2);
    let source = if let Some(slot) = find_slot_ref_prop(node, "content") {
        let field = to_camel_case_first_lower(slot);
        validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
        format!("mosaicRoot.{field}")
    } else {
        "null".to_string()
    };

    // UI41, #12028 item 1 — base props only (see `part_elevation_tier`'s
    // doc comment). No real `HostSurface` part declares `elevation` today,
    // but this mirrors `Row`/`Column`/`Stack`'s wiring for symmetry, since
    // both share `qml_rectangle_paint_lines`.
    let elevation = part_style_props(node, ctx).and_then(part_elevation_tier);
    let elevation_id = elevation.is_some().then(|| next_elevation_id(ctx));
    let mut out = String::new();
    writeln!(out, "{pad}Rectangle {{").unwrap();
    if let Some(id) = &elevation_id {
        writeln!(out, "{inner}id: {id}").unwrap();
    }
    writeln!(out, "{inner}objectName: \"mosaic-host-surface\"").unwrap();
    writeln!(out, "{inner}Layout.fillWidth: true").unwrap();
    writeln!(out, "{inner}Layout.fillHeight: true").unwrap();
    if let Some(props) = part_style_props(node, ctx) {
        for line in qml_layout_size_lines(props) {
            writeln!(out, "{inner}{line}").unwrap();
        }
        let paint = qml_rectangle_paint_lines(props);
        if paint.iter().all(|line| !line.starts_with("color:")) {
            writeln!(out, "{inner}color: \"transparent\"").unwrap();
        }
        for line in paint {
            writeln!(out, "{inner}{line}").unwrap();
        }
    } else {
        writeln!(out, "{inner}color: \"transparent\"").unwrap();
    }
    writeln!(out, "{inner}Loader {{").unwrap();
    writeln!(out, "{loader_inner}anchors.fill: parent").unwrap();
    writeln!(out, "{loader_inner}sourceComponent: {source}").unwrap();
    writeln!(out, "{inner}}}").unwrap();
    writeln!(out, "{pad}}}").unwrap();
    if let Some(id) = &elevation_id {
        out = qml_elevation_wrap(out, elevation, id, &pad);
    }
    Ok(out)
}

/// Find a prop on `node` whose value is an `EmitRef`. Returns the
/// emit's original (camelCased, `on`-prefixed) name.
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

/// Find a numeric prop on `node`. Used by `HostNumberInput` for
/// `min`/`max`/`step` compile-time numeric literals.
fn find_number_prop(node: &LayoutNode, prop_name: &str) -> Option<f64> {
    node.props.iter().find_map(|p| {
        if p.name == prop_name {
            if let LayoutPropValue::Number(n) = &p.value {
                return Some(*n);
            }
        }
        None
    })
}

// =====================================================================
// Type lowering
// =====================================================================

/// Map a `SlotType` to a `(qml-type, default-literal)` pair.
///
/// The default literal must be a valid QML expression that initialises a
/// property of the given type. The QML engine accepts `""` for `string`
/// and `url`; `0` for `real`; `false` for `bool`; `"#000000"` for `color`;
/// `[]` for `var`; and `null` for `Component`.
/// Build the `initialProperties.insert(...)` lines that carry story fixtures
/// into the generated Qt shell.
///
/// Emitted in slot-declaration order so output is deterministic. A fixture
/// naming a slot the component does not declare is skipped rather than
/// emitted: `setInitialProperties` warns at runtime for unknown properties,
/// and a silent warning in a demo app is worse than simply not showing the
/// value. Fixture validation (#14435) is where a bad name should be reported.
fn fixture_initial_property_lines(
    slots: &[SlotDecl],
    slot_values: &HashMap<String, String>,
) -> Vec<String> {
    let mut lines = Vec::new();
    for slot in slots {
        let Some(fixture) = slot_values.get(&slot.name) else {
            continue;
        };
        let camel = to_camel_case_first_lower(&slot.name);
        let value = qvariant_literal_for_fixture(&slot.r#type, fixture);
        lines.push(format!(
            "  initialProperties.insert(QStringLiteral(\"{camel}\"), {value});\n"
        ));
    }
    lines
}

/// Render a fixture as the C++ expression for its slot's declared type.
///
/// QML properties are typed (`property real count`), so a number slot handed
/// a `QStringLiteral` would be coerced or rejected at load. A value that does
/// not parse for its type falls back to a string literal rather than invalid
/// C++ -- rejecting it belongs to fixture validation (#14435), and emitting
/// uncompilable C++ would hide a bad fixture behind a build failure.
fn qvariant_literal_for_fixture(slot_type: &SlotType, fixture: &str) -> String {
    match slot_type {
        SlotType::Number => match fixture.trim().parse::<f64>() {
            Ok(value) if value.is_finite() => {
                let text = value.to_string();
                if text.contains('.') || text.contains('e') || text.contains('E') {
                    text
                } else {
                    format!("{text}.0")
                }
            }
            _ => format!("QStringLiteral(\"{}\")", escape_cpp_string(fixture)),
        },
        SlotType::Bool => match fixture.trim() {
            "true" => "true".to_string(),
            "false" => "false".to_string(),
            _ => format!("QStringLiteral(\"{}\")", escape_cpp_string(fixture)),
        },
        // Lists arrive as JSON text (#15428), and become a `QVariantList` (of
        // `QVariantList`s for rows) -- the shape a QML `var` list property
        // reads. A shape that does not match the slot is not inserted, so the
        // QML default stays.
        SlotType::List(_) => {
            let strings = |items: &[String]| {
                let cells: Vec<String> = items
                    .iter()
                    .map(|item| format!("QVariant(QStringLiteral(\"{}\"))", escape_cpp_string(item)))
                    .collect();
                format!("QVariantList{{{}}}", cells.join(", "))
            };
            match mosmodel_compiler::fixtures::parse_list_fixture(slot_type, fixture) {
                Some(mosmodel_compiler::fixtures::ListFixture::Text(items)) => {
                    format!("QVariant({})", strings(&items))
                }
                Some(mosmodel_compiler::fixtures::ListFixture::TextRows(rows)) => format!(
                    "QVariant(QVariantList{{{}}})",
                    rows.iter()
                        .map(|row| format!("QVariant({})", strings(row)))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                None => "QVariant(QVariantList{})".to_string(),
            }
        }
        _ => format!("QStringLiteral(\"{}\")", escape_cpp_string(fixture)),
    }
}

fn slot_type_to_qml(t: &SlotType) -> (&'static str, &'static str) {
    match t {
        SlotType::Text => ("string", "\"\""),
        // A one-of value is a name from a closed set, carried as a string.
        // Lowering it to a native enum is UI49 open question 2.
        SlotType::OneOf(_) => ("string", "\"\""),
        SlotType::Number => ("real", "0"),
        SlotType::Bool => ("bool", "false"),
        SlotType::Image => ("url", "\"\""),
        SlotType::Color => ("color", "\"#000000\""),
        SlotType::Node => ("Component", "null"),
        // QML has no statically typed generic array; `var` holds any JS array.
        // The Repeater / ListView models bind happily to a `var`-typed array.
        SlotType::List(_inner) => ("var", "[]"),
        // Component-typed slots (a named sub-component) lower to `Component`,
        // matching the same default behaviour as `node`.
        SlotType::Component(_) => ("Component", "null"),
    }
}

/// Helper for the (future) deeper list typing — unused for now but kept
/// to mirror the React emitter's shape and make the eventual switch
/// from `var` to a more specific QML type a single-site change.
#[allow(dead_code)]
fn list_inner_to_qml(t: &ListInnerType) -> &'static str {
    match t {
        ListInnerType::Text => "string",
        ListInnerType::Number => "real",
        ListInnerType::Bool => "bool",
        ListInnerType::Image => "url",
        ListInnerType::Color => "color",
        ListInnerType::Node => "Component",
        ListInnerType::Component(_) => "Component",
        ListInnerType::List(_) => "var",
    }
}

/// Map an `EmitPayloadType` to a QML parameter type.
///
/// QML's `signal` syntax takes typed parameters: `signal navigated(int row,
/// int col)`. Numbers lower to `real` (Qt's name for double-precision
/// floats); `text` to `string`; `bool` stays `bool`; `color` lowers to
/// `color`; `Component` payloads lower to `var` since we don't yet
/// resolve named sub-component types here.
fn emit_payload_to_qml(t: &EmitPayloadType) -> &'static str {
    match t {
        EmitPayloadType::Text => "string",
        EmitPayloadType::Number => "real",
        EmitPayloadType::Bool => "bool",
        EmitPayloadType::Color => "color",
        EmitPayloadType::Component(_) => "var",
    }
}

// =====================================================================
// Name conversion + safety helpers
// =====================================================================

/// Allocate one QML member name for every MIL emit in a component.
///
/// Existing non-conflicting names stay source-compatible (`onSave` remains
/// `save`). Names that QML reserves (`onDelete`), names already owned by the
/// generated root (`onMosaicEvent`), names inherited from `Item`, and names
/// occupied by component slots move into the compiler-owned `mosaicEmit…`
/// namespace. Safe names are reserved before escaped names are allocated, so
/// an authored `onMosaicEmitDelete` keeps its spelling and `onDelete` receives
/// a deterministic numeric suffix rather than stealing it.
fn allocate_qml_signal_names(
    interface: &MosmodelComponent,
    call_scopes: &HashMap<String, HashSet<ControlScope>>,
) -> Result<HashMap<String, String>, PipelineEmitError> {
    // Does `name` collide with a member of a control that calls `emit`?
    let shadowed = |emit: &str, name: &str| {
        call_scopes
            .get(emit)
            .is_some_and(|scopes| scopes.iter().any(|scope| scope.has_member(name)))
    };
    let mut lowered = Vec::with_capacity(interface.emits.len());
    let mut frequencies: HashMap<String, usize> = HashMap::new();

    for emit in &interface.emits {
        let base = lowered_qml_signal_name(&emit.name)?;
        *frequencies.entry(base.clone()).or_default() += 1;
        lowered.push((emit.name.clone(), base));
    }

    let mut occupied: HashSet<String> = [
        "mosaicRoot",
        "mosaicHost",
        "lastHostIntent",
        "applyMosaicProps",
        "applyMosaicResponse",
        "mosaicEvent",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();

    for slot in &interface.slots {
        let name = to_camel_case_first_lower(&slot.name);
        validate_safe_identifier(&name).map_err(PipelineEmitError::UnsafeSlotName)?;
        occupied.insert(name);
    }

    let mut allocated = HashMap::with_capacity(lowered.len());

    // Preserve every unique, non-reserved source spelling before allocating
    // escaped names. This keeps the fix backward-compatible for existing QML
    // hosts and makes allocation independent of declaration order.
    for (source, base) in &lowered {
        if frequencies.get(base) == Some(&1)
            && !is_qml_reserved_identifier(base)
            && !is_qml_item_member(base)
            && !shadowed(source, base)
            && !occupied.contains(base)
        {
            occupied.insert(base.clone());
            allocated.insert(source.clone(), base.clone());
        }
    }

    for (source, base) in lowered {
        if allocated.contains_key(&source) {
            continue;
        }

        let stem = format!("mosaicEmit{}", upper_first_ascii(&base));
        let mut candidate = stem.clone();
        let mut suffix = 2usize;
        while occupied.contains(&candidate)
            || is_qml_reserved_identifier(&candidate)
            || is_qml_item_member(&candidate)
            || shadowed(&source, &candidate)
        {
            candidate = format!("{stem}{suffix}");
            suffix += 1;
        }
        occupied.insert(candidate.clone());
        allocated.insert(source, candidate);
    }

    Ok(allocated)
}

fn lowered_qml_signal_name(emit_name: &str) -> Result<String, PipelineEmitError> {
    let lowered = strip_on_prefix(emit_name);
    let name = to_camel_case_first_lower(&lowered);
    validate_safe_identifier(&name).map_err(PipelineEmitError::UnsafeEmitName)?;
    Ok(name)
}

fn qml_signal_name(
    emit_name: &str,
    signal_names: &HashMap<String, String>,
) -> Result<String, PipelineEmitError> {
    signal_names
        .get(emit_name)
        .cloned()
        .ok_or_else(|| PipelineEmitError::UnsafeEmitName(emit_name.to_string()))
}

fn upper_first_ascii(name: &str) -> String {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::new();
    out.push(first.to_ascii_uppercase());
    out.extend(chars);
    out
}

/// ECMAScript/QML grammar words that cannot be declared as signal members.
/// This includes QML declaration modifiers because emitted files are parsed as
/// QML first and JavaScript second.
fn is_qml_reserved_identifier(name: &str) -> bool {
    matches!(
        name,
        "alias"
            | "as"
            | "break"
            | "case"
            | "catch"
            | "class"
            | "component"
            | "const"
            | "continue"
            | "debugger"
            | "default"
            | "delete"
            | "do"
            | "else"
            | "enum"
            | "export"
            | "extends"
            | "false"
            | "finally"
            | "for"
            | "function"
            | "id"
            | "if"
            | "import"
            | "in"
            | "instanceof"
            | "let"
            | "new"
            | "null"
            | "of"
            | "on"
            | "package"
            | "pragma"
            | "private"
            | "property"
            | "protected"
            | "public"
            | "readonly"
            | "required"
            | "return"
            | "signal"
            | "static"
            | "super"
            | "switch"
            | "this"
            | "throw"
            | "true"
            | "try"
            | "typeof"
            | "var"
            | "void"
            | "while"
            | "with"
            | "yield"
    )
}

/// The kind of Qt Quick control a signal call is written *inside*.
///
/// A handler such as `onClicked: toggle(i)` sits inside the Button, and QML
/// resolves an unqualified name against that control's own members before the
/// root's signals. So an emit lowering to `toggle`, called from a Button, called
/// `Button.toggle()` and the component's signal never fired — the toolkit's
/// Accordion, Select and DropdownMenu, and `ChecklistRun`'s `onToggle` (C2 of
/// #14018), were inert on Qt; `onClicked: click()` re-fired `clicked`, and
/// `onToggled: toggle()` flipped the box it came from.
///
/// Scoped per control rather than one global list, so only a *real* clash is
/// renamed: `select` fired from a Button keeps its name (a Button has no
/// `select`), and hosts that connect to such signals by name are unaffected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ControlScope {
    /// `Button`, `CheckBox`, `RadioButton` (AbstractButton + Control).
    Button,
    /// `TextField` / `TextArea` (TextInput / TextEdit + Control).
    TextInput,
    /// A `Text` carrying a link (`HostLink`).
    LinkText,
    /// `Popup` (`HostDialog`).
    Popup,
    /// `Slider` / `SpinBox`.
    Range,
}

impl ControlScope {
    /// The control a layout tag lowers to, if its handlers run inside one.
    fn of_tag(tag: &str) -> Option<ControlScope> {
        match tag {
            "HostButton" | "HostCheckbox" | "HostRadio" => Some(Self::Button),
            // HostNumberInput lowers to a TextField, not a SpinBox.
            "HostInput" | "Input" | "HostNumberInput" => Some(Self::TextInput),
            "HostLink" => Some(Self::LinkText),
            "HostDialog" => Some(Self::Popup),
            "HostSlider" => Some(Self::Range),
            _ => None,
        }
    }

    /// Whether `name` is a member this control adds over `Item` (those are
    /// [`is_qml_item_member`]'s job).
    fn has_member(self, name: &str) -> bool {
        const CONTROL: &[&str] = &[
            "background", "contentItem", "font", "hoverEnabled", "hovered", "locale",
            "mirrored", "padding", "palette", "spacing", "visualFocus",
        ];
        let own: &[&str] = match self {
            Self::Button => &[
                "action", "animateClick", "autoExclusive", "autoRepeat", "canceled",
                "checkState", "checkable", "checked", "click", "clicked", "display",
                "doubleClicked", "down", "icon", "indicator", "nextCheckState",
                "pressAndHold", "pressed", "released", "text", "toggle", "toggled",
                "tristate",
            ],
            Self::TextInput => &[
                "accepted", "clear", "copy", "cut", "deselect", "editingFinished",
                "ensureVisible", "getText", "insert", "length", "paste", "placeholderText",
                "pressAndHold", "pressed", "readOnly", "redo", "released", "remove", "select",
                "selectAll", "selectWord", "text", "textEdited", "undo",
            ],
            Self::LinkText => &["font", "linkActivated", "linkHovered", "text"],
            Self::Popup => &[
                "aboutToHide", "aboutToShow", "close", "closePolicy", "closed", "dim", "modal",
                "open", "opened",
            ],
            Self::Range => &["decrease", "increase", "moved", "value", "valueModified"],
        };
        own.contains(&name) || (self != Self::LinkText && CONTROL.contains(&name))
    }
}

/// For each emit, the controls whose handlers call it (walks the whole layout).
fn emit_call_scopes(root: &LayoutNode) -> HashMap<String, HashSet<ControlScope>> {
    let mut scopes: HashMap<String, HashSet<ControlScope>> = HashMap::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if let Some(scope) = ControlScope::of_tag(&node.tag) {
            for prop in &node.props {
                if let LayoutPropValue::EmitRef(emit) = &prop.value {
                    scopes.entry(emit.clone()).or_default().insert(scope);
                }
            }
        }
        stack.extend(node.children.iter());
    }
    scopes
}

/// Root `Item` members that a generated component signal must not redeclare.
/// The list covers the stable Item/QtObject surface used by Mosaic shells;
/// backend-owned `mosaic…` members are reserved separately by the allocator.
fn is_qml_item_member(name: &str) -> bool {
    matches!(
        name,
        "activeFocus"
            | "activeFocusChanged"
            | "anchors"
            | "children"
            | "childrenChanged"
            | "childrenRect"
            | "clip"
            | "clipChanged"
            | "containmentMask"
            | "data"
            | "destroy"
            | "destroyed"
            | "enabled"
            | "enabledChanged"
            | "focus"
            | "focusChanged"
            | "height"
            | "heightChanged"
            | "implicitHeight"
            | "implicitHeightChanged"
            | "implicitWidth"
            | "implicitWidthChanged"
            | "layer"
            | "objectName"
            | "objectNameChanged"
            | "opacity"
            | "opacityChanged"
            | "parent"
            | "parentChanged"
            | "resources"
            | "rotation"
            | "rotationChanged"
            | "scale"
            | "scaleChanged"
            | "state"
            | "stateChanged"
            | "states"
            | "transform"
            | "transformOrigin"
            | "transitions"
            | "visible"
            | "visibleChanged"
            | "width"
            | "widthChanged"
            | "x"
            | "xChanged"
            | "y"
            | "yChanged"
            | "z"
            | "zChanged"
    )
}

/// Convert `kebab-case` (and `lowerCamelCase` / `PascalCase`) to
/// `lowerCamelCase`. The first character of the output is lowered
/// unconditionally so PascalCase inputs (e.g. an emit name like
/// `OnNavigate` accidentally typed) still produce a JS-style identifier.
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

/// Strip a leading `on` prefix from an emit name, if present.
/// `onNavigate` → `Navigate`; `onEditCommit` → `EditCommit`. Leaves the
/// rest untouched. The caller then runs `to_camel_case_first_lower` to
/// lowercase the first letter.
fn strip_on_prefix(s: &str) -> String {
    if let Some(rest) = s.strip_prefix("on") {
        if let Some(first) = rest.chars().next() {
            if first.is_ascii_uppercase() {
                return rest.to_string();
            }
        }
    }
    s.to_string()
}

/// `true` iff `s` is `[_a-zA-Z][_a-zA-Z0-9]*`. The same shape works for
/// JavaScript and QML identifiers; QML's reserved-name rules are a
/// concern at a higher level (UI21 §2.4) and out of scope for the safety
/// check here.
fn is_safe_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Result-style wrapper around `is_safe_identifier` so callers can use the
/// `?` operator with `map_err`.
fn validate_safe_identifier(s: &str) -> Result<(), String> {
    if is_safe_identifier(s) {
        Ok(())
    } else {
        Err(s.to_string())
    }
}

/// Escape a string for embedding inside a QML double-quoted string literal.
///
/// QML string literals follow JavaScript conventions: `\` and `"` must be
/// backslash-escaped; newlines pass through as a literal newline (QML's
/// parser tolerates that in multi-line strings, though most authoring
/// tools prefer to escape).
fn escape_qml_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            // A raw CR ends a QML/JS string literal, which fails the build.
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out
}

/// Escape text for the inside of a C++ `QStringLiteral("...")` in the
/// generated `main.cpp`.
///
/// `escape_qml_string` is NOT enough here, and using it was an injection
/// (found by the #15428 security review). C++ splices lines -- deletes a
/// backslash followed by a line ending -- before it reads string literals,
/// and GCC and Clang treat a bare CR as a line ending. A fixture of
/// backslash, CR, quote therefore escaped to `\\` CR `\"`; the splice
/// removed the middle backslash and the CR, and the `\\"` that was left
/// closed the literal, so the rest of the fixture compiled as C++.
///
/// Every character that is not plain printable ASCII is therefore written as
/// an escape that cannot be split or extended:
///
/// | input               | output                        |
/// |---------------------|-------------------------------|
/// | backslash, quote    | `\\`, `\"`                    |
/// | `?`                 | `\?` (no trigraph, ever)      |
/// | other, up to U+00FF | `\ooo`, exactly three octal   |
/// | above U+00FF        | `\uXXXX` / `\UXXXXXXXX`       |
///
/// Octal rather than hex: a hex escape is greedy and would swallow any hex
/// digits that follow it. `QStringLiteral` is a UTF-16 literal, where
/// universal character names are exact whatever the compiler's source
/// encoding is.
fn escape_cpp_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let code = ch as u32;
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '?' => out.push_str("\\?"),
            ' '..='~' => out.push(ch),
            // Up to U+00FF as octal too: C++ allows a universal character
            // name for a C1 control inside a literal, but not every compiler
            // is known to agree, and `\ooo` in a UTF-16 literal is exactly
            // that code unit anyway.
            _ if code <= 0xFF => out.push_str(&format!("\\{code:03o}")),
            _ if code <= 0xFFFF => out.push_str(&format!("\\u{code:04X}")),
            _ => out.push_str(&format!("\\U{code:08X}")),
        }
    }
    out
}

// =====================================================================
// Tests
// =====================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use moslayout_compiler::{LayoutNode, LayoutProp};
    use mosmodel_compiler::{EmitParam, ListInnerType};

    // -------- Test fixtures --------

    fn empty_style(component: &str) -> StyleDef {
        StyleDef {
            component_name: component.to_string(),
            parts: Vec::new(),
        }
    }

    /// Nest `node` under an unstyled `Box`, so it is not the layout root.
    ///
    /// A `Row` / `Column` root binds to the component root (UI21 §2.2): its
    /// wrapper is anchored and its content inset by margins instead of
    /// `x`/`y`. Tests about the ordinary, nested wrapper shape use this so
    /// they keep testing that shape.
    fn under_box(node: LayoutNode) -> LayoutNode {
        LayoutNode {
            tag: "Box".to_string(),
            part_name: None,
            props: vec![],
            children: vec![node],
        }
    }

    fn single_box_layout(component: &str) -> LayoutDef {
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

    fn emit_decl(name: &str, params: Vec<EmitParam>) -> EmitDecl {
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

    /// Four different padding edges survive (#15247).
    ///
    /// `qml_padding` read ONE value -- `padding`, else `padding-top`, else
    /// `padding-bottom` -- and fanned it to all four edges; `padding-left`
    /// and `padding-right` were never read at all. Trestle's emitted QML had
    /// 42 padding groups of four and all 42 were internally uniform, against
    /// 19+ parts authoring four different edges.
    ///
    /// `childrenRect.x` IS the left inset, because the inner element sits at
    /// `x: left` -- so the trailing term on `implicitWidth` supplies the
    /// RIGHT side, not a second copy of the left. The values below are all
    /// different so a swapped edge fails rather than passing by symmetry.
    #[test]
    fn four_distinct_padding_edges_survive() {
        let m = component("X", vec![], vec![]);
        let style = StyleDef {
            component_name: "X".into(),
            parts: vec![PartStyle {
                name: "detail".into(),
                base: vec![
                    sp("padding-left", "47px"),
                    sp("padding-top", "15px"),
                    sp("padding-right", "16px"),
                    sp("padding-bottom", "17px"),
                    sp("background", "#252019"),
                ],
                transitions: vec![],
                states: vec![],
            }],
        };
        let l = LayoutDef {
            component_name: "X".into(),
            root: under_box(LayoutNode {
                tag: "Column".into(),
                part_name: Some("detail".into()),
                props: vec![],
                // The inset is applied to the inner CONTENT element, so a
                // childless Box has nothing to inset and emits no x/y at all.
                children: vec![LayoutNode {
                    tag: "Text".into(),
                    part_name: None,
                    props: vec![lp("content", LayoutPropValue::String("hi".into()))],
                    children: vec![],
                }],
            }),
        };
        let out = from_pipeline(&m, &l, &style).unwrap().output;
        assert!(out.contains("x: 47"), "left inset:\n{out}");
        assert!(out.contains("y: 15"), "top inset:\n{out}");
        assert!(
            out.contains("implicitWidth: childrenRect.x + childrenRect.width + 16"),
            "the trailing term is the RIGHT edge:\n{out}"
        );
        assert!(
            out.contains("implicitHeight: childrenRect.y + childrenRect.height + 17"),
            "the trailing term is the BOTTOM edge:\n{out}"
        );
    }

    /// A malformed length is declined, not passed through.
    ///
    /// `qml_px_or_none` is a charset filter, so `1.2.3` and `-` survive it
    /// and would reach the generated QML verbatim -- `x: -` does not parse at
    /// all, and `implicitWidth: .. + 1-2` parses with the `-2` binding to the
    /// whole sum. Raised in review of #15247.
    #[test]
    fn a_malformed_padding_length_is_declined() {
        for bad in ["1.2.3", "-", "..", "5-"] {
            assert!(
                qml_padding_px(bad).is_none(),
                "{bad:?} must not reach generated QML"
            );
        }
        // The control: well-formed lengths still pass, and re-serialise to
        // exactly what they were, so this cannot pass by rejecting everything.
        assert_eq!(qml_padding_px("12px").as_deref(), Some("12"));
        assert_eq!(qml_padding_px("12.5").as_deref(), Some("12.5"));
        assert_eq!(qml_padding_px("0").as_deref(), Some("0"));
        // CSS has no negative padding; decline rather than clamp.
        assert!(qml_padding_px("-3px").is_none());
    }

    /// A longhand alone still earns the wrapper.
    ///
    /// `needs_container_wrapper` asked only about the shorthand, so a part
    /// whose only padding was `padding-left` got no wrapper and the inset
    /// reached nothing.
    #[test]
    fn a_padding_longhand_alone_still_earns_a_wrapper() {
        let m = component("X", vec![], vec![]);
        let style = StyleDef {
            component_name: "X".into(),
            parts: vec![PartStyle {
                name: "detail".into(),
                base: vec![sp("padding-left", "12px")],
                transitions: vec![],
                states: vec![],
            }],
        };
        let l = LayoutDef {
            component_name: "X".into(),
            root: under_box(LayoutNode {
                tag: "Column".into(),
                part_name: Some("detail".into()),
                props: vec![],
                children: vec![LayoutNode {
                    tag: "Text".into(),
                    part_name: None,
                    props: vec![lp("content", LayoutPropValue::String("hi".into()))],
                    children: vec![],
                }],
            }),
        };
        let out = from_pipeline(&m, &l, &style).unwrap().output;
        assert!(out.contains("x: 12"), "the longhand must reach the inset:\n{out}");
        // ...and the edges nobody mentioned are zero, not a copy of the left.
        assert!(out.contains("y: 0"), "an unmentioned edge is zero:\n{out}");
    }

    /// The CSS `border` shorthand reaches the emitted QML (#15255).
    ///
    /// Nothing read the plain `border` property, and VisiCalc is the one
    /// product that authors it -- so VisiCalc rendered with NO borders at all
    /// on Qt: no cell borders, no grid rules, no outline on the formula
    /// field. Expanding it where a part's props are assembled lets every
    /// existing reader pick it up.
    ///
    /// Asserted through `from_pipeline`, not against the expansion helper, so
    /// this pins that the expansion is actually REACHED. A helper-level test
    /// would pass with the call site deleted.
    #[test]
    fn the_border_shorthand_reaches_the_emitted_qml() {
        let m = component("X", vec![], vec![]);
        let style = StyleDef {
            component_name: "X".into(),
            parts: vec![PartStyle {
                name: "cell".into(),
                base: vec![sp("border", "1px solid #32463b")],
                transitions: vec![],
                states: vec![],
            }],
        };
        let l = LayoutDef {
            component_name: "X".into(),
            root: LayoutNode {
                tag: "Box".into(),
                part_name: Some("cell".into()),
                props: vec![],
                children: vec![],
            },
        };
        let out = from_pipeline(&m, &l, &style).unwrap().output;
        assert!(out.contains("border.width: 1"), "got:\n{out}");
        assert!(out.contains("border.color: \"#32463b\""), "got:\n{out}");
    }

    /// A zero-width shorthand means NO border, not a zero-width one.
    ///
    /// This is the control for the test above -- without it, that one would
    /// also pass if the emitter had started drawing a border unconditionally.
    /// It is also the lesson #15248 paid for on Compose, where a zero width
    /// asked for a one-pixel hairline rather than for nothing.
    #[test]
    fn a_zero_width_border_shorthand_draws_nothing() {
        let m = component("X", vec![], vec![]);
        let style = StyleDef {
            component_name: "X".into(),
            parts: vec![PartStyle {
                name: "cell".into(),
                base: vec![sp("border", "0px")],
                transitions: vec![],
                states: vec![],
            }],
        };
        let l = LayoutDef {
            component_name: "X".into(),
            root: LayoutNode {
                tag: "Box".into(),
                part_name: Some("cell".into()),
                props: vec![],
                children: vec![],
            },
        };
        let out = from_pipeline(&m, &l, &style).unwrap().output;
        assert!(!out.contains("border.width"), "got:\n{out}");
    }

    /// An explicit longhand wins over the shorthand on its own property.
    #[test]
    fn a_border_longhand_overrides_the_shorthand() {
        let m = component("X", vec![], vec![]);
        let style = StyleDef {
            component_name: "X".into(),
            parts: vec![PartStyle {
                name: "cell".into(),
                base: vec![
                    sp("border", "1px solid #32463b"),
                    sp("border-color", "#9bd3ad"),
                ],
                transitions: vec![],
                states: vec![],
            }],
        };
        let l = LayoutDef {
            component_name: "X".into(),
            root: LayoutNode {
                tag: "Box".into(),
                part_name: Some("cell".into()),
                props: vec![],
                children: vec![],
            },
        };
        let out = from_pipeline(&m, &l, &style).unwrap().output;
        assert!(out.contains("border.color: \"#9bd3ad\""), "got:\n{out}");
        assert!(!out.contains("#32463b"), "the shorthand colour must lose:\n{out}");
    }

    #[test]
    fn typography_emits_one_fallback_and_native_restore_binding() {
        let m = component("X", vec![slot("text-size", SlotType::Number, false)], vec![]);
        let style = StyleDef { component_name: "X".into(), parts: vec![PartStyle {
            name: "label".into(), base: vec![sp("font-size", "13px")], transitions: vec![], states: vec![],
        }] };
        for tag in ["Text", "HostInput", "HostButton"] {
            let l = LayoutDef { component_name: "X".into(), root: LayoutNode {
                tag: tag.into(), part_name: Some("label".into()),
                props: vec![lp("font-size", LayoutPropValue::SlotRef("text-size".into()))], children: vec![],
            }};
            let out = from_pipeline(&m, &l, &style).unwrap().output;
            assert_eq!(out.matches("font.pixelSize: 13").count(), 1, "{out}");
            assert_eq!(out.matches("Binding on font.pixelSize").count(), 1, "{out}");
            assert!(out.contains("restoreMode: Binding.RestoreBindingOrValue"));
            assert!(out.contains("Math.round(mosaicRoot.textSize) <= 2147483647"));
        }
        let mut table = canonical_native_table_layout();
        table.root.props.push(lp("font-size", LayoutPropValue::SlotRef("text-size".into())));
        let out = from_pipeline(&m, &table, &empty_style("X")).unwrap().output;
        assert!(out.contains("TableView {"));
        assert!(out.matches("Binding on font.pixelSize").count() >= 2, "{out}");
    }

    #[test]
    fn typography_rejects_invalid_literals_syntax_and_placements() {
        let m = component("X", vec![], vec![]);
        for value in [LayoutPropValue::Number(0.0), LayoutPropValue::Number(-1.0),
            LayoutPropValue::Number(f64::NAN), LayoutPropValue::Number(1e100), LayoutPropValue::Number(0.1),
            LayoutPropValue::String("large".into()), LayoutPropValue::Expr("size * 2".into()),
            LayoutPropValue::SlotRef("bad;code".into())] {
            let mut l = single_box_layout("X"); l.root.tag = "Text".into();
            l.root.props.push(lp("font-size", value));
            assert!(matches!(from_pipeline(&m, &l, &empty_style("X")), Err(PipelineEmitError::InvalidTypography(_))));
        }
        let mut l = single_box_layout("X"); l.root.props.push(lp("font-size", LayoutPropValue::Number(19.5)));
        assert!(!has_native_font_size(&l.root));
        assert!(from_pipeline(&m, &l, &empty_style("X")).is_err());
        l.root.tag = "Text".into();
        assert!(from_pipeline(&m, &l, &empty_style("X")).unwrap().output.contains("Math.round(19.5)"));
    }

    // -------- Test 1: empty layout produces a valid QML skeleton --------

    /// The minimum case: a component with no slots, no emits, and a single
    /// `Box` layout. Should produce a complete QML file with the
    /// auto-generated banner, both imports, and a root `Item` wrapping a
    /// child `Item`.
    #[test]
    fn empty_component_emits_valid_qml_skeleton() {
        let m = component("Empty", vec![], vec![]);
        let l = single_box_layout("Empty");
        let s = empty_style("Empty");
        let result = from_pipeline(&m, &l, &s).expect("emit ok");
        assert!(result
            .output
            .starts_with("// Auto-generated by mosaic-emit-qt"));
        assert!(result.output.contains("pragma ComponentBehavior: Bound"));
        assert!(result.output.contains("import QtQuick"));
        assert!(result.output.contains("import QtQuick.Layouts"));
        assert!(result.output.contains("Item {"));
        // The Box lowering → child Item.
        let item_count = result.output.matches("Item {").count();
        assert!(
            item_count >= 2,
            "expected root Item + Box Item: {}",
            result.output
        );
        assert_eq!(result.component_name, "Empty");
    }

    // -------- Test 2: slots become QML property declarations --------

    /// Each `SlotDecl` becomes one `property <type> <camelName>: <default>`
    /// line on the root `Item`. The slot names (kebab-case) are converted
    /// to camelCase to match the QML JS-style property convention.
    #[test]
    fn slots_lower_to_qml_property_declarations() {
        let m = component(
            "Card",
            vec![
                slot("display-name", SlotType::Text, true),
                slot("avatar-url", SlotType::Image, true),
                slot("is-active", SlotType::Bool, false),
            ],
            vec![],
        );
        let result = from_pipeline(&m, &single_box_layout("Card"), &empty_style("Card")).unwrap();
        assert!(
            result.output.contains("property string displayName: \"\""),
            "missing displayName property in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("property url avatarUrl: \"\""),
            "missing avatarUrl property in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("property bool isActive: false"),
            "missing isActive property in:\n{}",
            result.output
        );
    }

    // -------- Test 3: each slot type maps to the right QML primitive --------

    /// Sanity check for the type table: number → real, color → color,
    /// list<T> → var, node → Component, Component(X) → Component.
    #[test]
    fn slot_types_map_to_qml_types() {
        let m = component(
            "Misc",
            vec![
                slot("count", SlotType::Number, true),
                slot("tint", SlotType::Color, true),
                slot("items", SlotType::List(Box::new(ListInnerType::Text)), true),
                slot("body", SlotType::Node, true),
                slot("child", SlotType::Component("Avatar".to_string()), true),
            ],
            vec![],
        );
        let result = from_pipeline(&m, &single_box_layout("Misc"), &empty_style("Misc")).unwrap();
        assert!(result.output.contains("property real count: 0"));
        assert!(result.output.contains("property color tint: \"#000000\""));
        assert!(result.output.contains("property var items: []"));
        assert!(result.output.contains("property Component body: null"));
        assert!(result.output.contains("property Component child: null"));
    }

    // -------- Test 4: emits become QML signal declarations --------

    /// Every `EmitDecl` becomes one `signal <name>(...)` line. The `on`
    /// prefix is stripped (UI24 §5) before camelCasing the first letter,
    /// so `onNavigate` → `signal navigate()`.
    #[test]
    fn emits_lower_to_qml_signals_with_on_prefix_stripped() {
        let m = component(
            "Grid",
            vec![],
            vec![
                emit_decl("onNavigate", vec![]),
                emit_decl("onEditCommit", vec![]),
            ],
        );
        let result = from_pipeline(&m, &single_box_layout("Grid"), &empty_style("Grid")).unwrap();
        assert!(
            result.output.contains("signal navigate()"),
            "missing 'signal navigate()' in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("signal editCommit()"),
            "missing 'signal editCommit()' in:\n{}",
            result.output
        );
        assert!(result.output.contains("signal mosaicEvent(var event)"));
        assert!(
            result
                .output
                .contains("onNavigate: function() { mosaicEvent({ \"event\": \"onNavigate\" }) }"),
            "missing generic navigate Mosaic event in:\n{}",
            result.output
        );
        assert!(
            result.output.contains(
                "onEditCommit: function() { mosaicEvent({ \"event\": \"onEditCommit\" }) }"
            ),
            "missing generic editCommit Mosaic event in:\n{}",
            result.output
        );
    }

    #[test]
    fn reserved_emit_name_is_escaped_consistently_without_changing_event_envelope() {
        let m = component("Notes", vec![], vec![emit_decl("onDelete", vec![])]);
        let l = LayoutDef {
            component_name: "Notes".to_string(),
            root: LayoutNode {
                tag: "HostButton".to_string(),
                part_name: None,
                props: vec![
                    LayoutProp {
                        name: "label".to_string(),
                        value: LayoutPropValue::String("Delete".to_string()),
                    },
                    LayoutProp {
                        name: "onClick".to_string(),
                        value: LayoutPropValue::EmitRef("onDelete".to_string()),
                    },
                ],
                children: Vec::new(),
            },
        };

        let result = from_pipeline(&m, &l, &empty_style("Notes")).unwrap();
        assert!(result.output.contains("signal mosaicEmitDelete()"));
        assert!(result.output.contains(
            "onMosaicEmitDelete: function() { mosaicEvent({ \"event\": \"onDelete\" }) }"
        ));
        assert!(result.output.contains("onClicked: mosaicEmitDelete()"));
        assert!(!result.output.contains("signal delete()"));
    }

    #[test]
    fn escaped_emit_allocation_preserves_existing_safe_signal_name() {
        let m = component(
            "Notes",
            vec![],
            vec![
                emit_decl("onDelete", vec![]),
                emit_decl("onMosaicEmitDelete", vec![]),
            ],
        );
        let result = from_pipeline(&m, &single_box_layout("Notes"), &empty_style("Notes")).unwrap();

        assert!(result.output.contains("signal mosaicEmitDelete2()"));
        assert!(result.output.contains("signal mosaicEmitDelete()"));
        assert!(result.output.contains(
            "onMosaicEmitDelete2: function() { mosaicEvent({ \"event\": \"onDelete\" }) }"
        ));
        assert!(result.output.contains(
            "onMosaicEmitDelete: function() { mosaicEvent({ \"event\": \"onMosaicEmitDelete\" }) }"
        ));
    }

    #[test]
    fn signal_allocation_avoids_slot_generated_and_item_members() {
        let m = component(
            "Collisions",
            vec![slot("save", SlotType::Text, true)],
            vec![
                emit_decl("onSave", vec![]),
                emit_decl("onMosaicEvent", vec![]),
                emit_decl("onWidth", vec![]),
            ],
        );
        let result = from_pipeline(
            &m,
            &single_box_layout("Collisions"),
            &empty_style("Collisions"),
        )
        .unwrap();

        assert!(result.output.contains("signal mosaicEmitSave()"));
        assert!(result.output.contains("signal mosaicEmitMosaicEvent()"));
        assert!(result.output.contains("signal mosaicEmitWidth()"));
        assert!(!result.output.contains("signal save()"));
        assert_eq!(
            result
                .output
                .matches("signal mosaicEvent(var event)")
                .count(),
            1
        );
    }

    // -------- Test 5: parameterised emits produce typed signal params --------

    /// Emit params with kebab-case names lower to camelCase QML params,
    /// each carrying a typed prefix (`int`/`real`/`string`/...). The
    /// number type lowers to QML's `real`.
    #[test]
    fn emit_params_become_typed_signal_parameters() {
        let m = component(
            "Grid",
            vec![],
            vec![emit_decl(
                "onSelect",
                vec![
                    param("start-row", EmitPayloadType::Number),
                    param("start-col", EmitPayloadType::Number),
                ],
            )],
        );
        let result = from_pipeline(&m, &single_box_layout("Grid"), &empty_style("Grid")).unwrap();
        assert!(
            result
                .output
                .contains("signal select(real startRow, real startCol)"),
            "expected typed params, got:\n{}",
            result.output
        );
        assert!(
            result.output.contains(
                "onSelect: function(startRow, startCol) { mosaicEvent({ \"event\": \"onSelect\", \"startRow\": startRow, \"startCol\": startCol }) }"
            ),
            "expected payload to flow into generic Mosaic event, got:\n{}",
            result.output
        );
    }

    // -------- Test 6: kebab→camel conversion for slots and signals --------

    /// Explicit test for the kebab→camel conversion, covering both the
    /// property and the signal halves and a multi-segment kebab name
    /// (`a11y-label-text` → `a11yLabelText`).
    #[test]
    fn kebab_names_convert_to_camel_case() {
        let m = component(
            "X",
            vec![slot("a11y-label-text", SlotType::Text, true)],
            vec![emit_decl(
                "onUserClickedHere",
                vec![param("event-row", EmitPayloadType::Number)],
            )],
        );
        let result = from_pipeline(&m, &single_box_layout("X"), &empty_style("X")).unwrap();
        assert!(result.output.contains("a11yLabelText"));
        assert!(result
            .output
            .contains("signal userClickedHere(real eventRow)"));
        assert!(result
            .output
            .contains("onUserClickedHere: function(eventRow) { mosaicEvent({ \"event\": \"onUserClickedHere\", \"eventRow\": eventRow }) }"));
    }

    // -------- Test 7: Row → RowLayout, Column → ColumnLayout --------

    /// Both moslayout container primitives lower to their QtQuick.Layouts
    /// counterparts. A `Row` containing a `Box` renders as
    /// `RowLayout { Item { } }`.
    #[test]
    fn row_and_column_lower_to_layout_managers() {
        // Row
        let m = component("X", vec![], vec![]);
        let row_layout = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "Row".to_string(),
                part_name: None,
                props: Vec::new(),
                children: vec![LayoutNode {
                    tag: "Box".to_string(),
                    part_name: None,
                    props: Vec::new(),
                    children: Vec::new(),
                }],
            },
        };
        let row_result = from_pipeline(&m, &row_layout, &empty_style("X")).unwrap();
        assert!(
            row_result.output.contains("RowLayout {"),
            "got:\n{}",
            row_result.output
        );

        // Column
        let col_layout = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "Column".to_string(),
                part_name: None,
                props: Vec::new(),
                children: Vec::new(),
            },
        };
        let col_result = from_pipeline(&m, &col_layout, &empty_style("X")).unwrap();
        assert!(
            col_result.output.contains("ColumnLayout {"),
            "got:\n{}",
            col_result.output
        );
    }

    // -------- Test 8: Text content from slot ref --------

    /// `Text { content: slot: display-name }` lowers to a `Text { text:
    /// displayName }` element — note the *bare identifier* binding, not a
    /// quoted literal. QML resolves the bare name against the surrounding
    /// `property` scope (the wrapping `Item`).
    #[test]
    fn text_content_slot_ref_emits_bare_identifier_binding() {
        let m = component(
            "Label",
            vec![slot("display-name", SlotType::Text, true)],
            vec![],
        );
        let l = LayoutDef {
            component_name: "Label".to_string(),
            root: LayoutNode {
                tag: "Text".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "content".to_string(),
                    value: LayoutPropValue::SlotRef("display-name".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let result = from_pipeline(&m, &l, &empty_style("Label")).unwrap();
        assert!(
            result.output.contains("Text {"),
            "missing Text element in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("text: displayName"),
            "missing slot-ref text binding in:\n{}",
            result.output
        );
        // It must NOT be a quoted literal.
        assert!(
            !result.output.contains("text: \"displayName\""),
            "slot ref must be bare identifier, not string"
        );
    }

    /// A bare NAME in `content:` is a variable, never its own spelling.
    ///
    /// | authored                      | bound by           | emitted          |
    /// |-------------------------------|--------------------|------------------|
    /// | `For (…, as: row-item)` body  | delegate property  | `text: rowItem`  |
    /// | `For (…, index: i)` body      | delegate property  | `text: i`        |
    /// | `content: display-name`       | the root's slot    | `text: displayName` |
    ///
    /// Before the fix each of these quoted the NAME, so every row of a list
    /// showed the word "row-item" instead of the row.
    #[test]
    fn text_content_bare_name_reads_the_variable() {
        fn for_over_rows(binding: &str, index: Option<&str>, shown: &str) -> LayoutNode {
            let mut props = vec![
                LayoutProp {
                    name: "each".to_string(),
                    value: LayoutPropValue::SlotRef("rows".to_string()),
                },
                LayoutProp {
                    name: "as".to_string(),
                    value: LayoutPropValue::Keyword(binding.to_string()),
                },
            ];
            if let Some(index) = index {
                props.push(LayoutProp {
                    name: "index".to_string(),
                    value: LayoutPropValue::Keyword(index.to_string()),
                });
            }
            LayoutNode {
                tag: "For".to_string(),
                part_name: None,
                props,
                children: vec![bare_text(shown)],
            }
        }
        fn bare_text(name: &str) -> LayoutNode {
            LayoutNode {
                tag: "Text".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "content".to_string(),
                    value: LayoutPropValue::Keyword(name.to_string()),
                }],
                children: Vec::new(),
            }
        }
        let m = component(
            "Ledger",
            vec![
                slot("rows", SlotType::List(Box::new(ListInnerType::Text)), true),
                slot("display-name", SlotType::Text, true),
            ],
            vec![],
        );
        let l = LayoutDef {
            component_name: "Ledger".to_string(),
            root: LayoutNode {
                tag: "Column".to_string(),
                part_name: None,
                props: Vec::new(),
                children: vec![
                    bare_text("display-name"),
                    for_over_rows("row-item", None, "row-item"),
                    for_over_rows("row", Some("i"), "i"),
                ],
            },
        };
        let out = from_pipeline(&m, &l, &empty_style("Ledger")).unwrap().output;
        assert!(out.contains("property var rowItem: modelData"), "{out}");
        assert!(out.contains("property int i: index"), "{out}");
        for (binding, spelling) in [
            ("text: rowItem", "row-item"),
            ("text: i", "i"),
            ("text: displayName", "display-name"),
        ] {
            assert!(out.contains(binding), "missing `{binding}` in:\n{out}");
            assert!(
                !out.contains(&format!("text: \"{spelling}\"")),
                "`{spelling}` must not be quoted as a label:\n{out}"
            );
        }
    }

    /// Slot text is application data, so it must render as plain text. Qt's
    /// default `Text.AutoText` would *interpret* a value like
    /// `<img src="https://…">` as StyledText and fetch the URL (a tracking
    /// beacon), or restyle the row with `<font>`. See [`QML_PLAIN_TEXT`].
    #[test]
    fn text_bound_to_a_slot_renders_as_plain_text() {
        let m = component(
            "Label",
            vec![slot("display-name", SlotType::Text, true)],
            vec![],
        );
        let l = LayoutDef {
            component_name: "Label".to_string(),
            root: LayoutNode {
                tag: "Text".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "content".to_string(),
                    value: LayoutPropValue::SlotRef("display-name".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let out = from_pipeline(&m, &l, &empty_style("Label")).unwrap().output;
        assert!(
            out.contains("textFormat: Text.PlainText"),
            "slot text must not be interpreted as markup:\n{out}"
        );
        assert_eq!(out.matches("textFormat:").count(), 1, "exactly one format:\n{out}");
    }

    /// A Controls label is a `QQuickText` at `AutoText` too (Button's
    /// `IconLabel`, CheckBox/RadioButton's `CheckLabel`), so a *data-bound*
    /// label gets a plain-text `contentItem`; an author-written literal keeps
    /// the default label. See [`plain_label_content_item`].
    #[test]
    fn data_bound_control_labels_render_as_plain_text_and_literals_do_not_change() {
        fn one(tag: &str, label: LayoutPropValue) -> String {
            let m = component("X", vec![slot("name", SlotType::Text, true)], vec![]);
            let l = LayoutDef {
                component_name: "X".to_string(),
                root: LayoutNode {
                    tag: tag.to_string(),
                    part_name: None,
                    props: vec![LayoutProp {
                        name: "label".to_string(),
                        value: label,
                    }],
                    children: Vec::new(),
                },
            };
            from_pipeline(&m, &l, &empty_style("X")).unwrap().output
        }
        for tag in ["HostButton", "HostCheckbox", "HostRadio"] {
            let bound = one(tag, LayoutPropValue::SlotRef("name".to_string()));
            assert!(bound.contains("text: name"), "{tag} keeps its text:\n{bound}");
            assert!(bound.contains("contentItem: Text {"), "{tag} overrides its label:\n{bound}");
            assert!(bound.contains("textFormat: Text.PlainText"), "{tag}:\n{bound}");
            assert!(bound.contains("text: parent ? parent.text"), "{tag}:\n{bound}");

            let expr = one(tag, LayoutPropValue::Expr("( row [ 2 ] )".to_string()));
            assert!(expr.contains("textFormat: Text.PlainText"), "{tag} expr:\n{expr}");

            let literal = one(tag, LayoutPropValue::String("Save".to_string()));
            assert!(literal.contains("text: \"Save\""));
            assert!(!literal.contains("contentItem: Text"), "{tag} literal unchanged:\n{literal}");
        }
        let check = one("HostCheckbox", LayoutPropValue::SlotRef("name".to_string()));
        assert!(check.contains("parent.indicator.width + parent.spacing"), "clears the indicator");
    }

    // -------- Test 9: Text content from string literal --------

    /// `Text { content: "Hello" }` lowers to `text: "Hello"` (with the
    /// quoting). String values are escaped per QML rules so authors can
    /// safely use embedded `"` or `\`.
    #[test]
    fn text_content_string_literal_emits_quoted_text() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "Text".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "content".to_string(),
                    value: LayoutPropValue::String("Hello \"world\"".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("text: \"Hello \\\"world\\\"\""),
            "missing escaped string literal in:\n{}",
            result.output
        );
    }

    #[test]
    fn text_accessibility_metadata_lowers_to_qml_accessible_properties() {
        let m = component(
            "Title",
            vec![slot("spoken-title", SlotType::Text, true)],
            vec![],
        );
        let l = LayoutDef {
            component_name: "Title".to_string(),
            root: LayoutNode {
                tag: "Text".to_string(),
                part_name: None,
                props: vec![
                    LayoutProp {
                        name: "content".to_string(),
                        value: LayoutPropValue::String("Visible title".to_string()),
                    },
                    LayoutProp {
                        name: "a11y-label".to_string(),
                        value: LayoutPropValue::SlotRef("spoken-title".to_string()),
                    },
                    LayoutProp {
                        name: "a11y-role".to_string(),
                        value: LayoutPropValue::Keyword("heading".to_string()),
                    },
                ],
                children: Vec::new(),
            },
        };
        let out = from_pipeline(&m, &l, &empty_style("Title")).unwrap().output;
        assert!(out.contains("Accessible.name: spokenTitle"));
        assert!(out.contains("Accessible.role: Accessible.Heading"));

        let mut hidden = l;
        hidden.root.props = vec![LayoutProp {
            name: "a11y-hidden".to_string(),
            value: LayoutPropValue::Keyword("true".to_string()),
        }];
        let hidden_out = from_pipeline(&m, &hidden, &empty_style("Title"))
            .unwrap()
            .output;
        assert!(hidden_out.contains("Accessible.ignored: true"));
    }

    // -------- Test 10: Image source binding --------

    /// `Image { source: "/path/img.png" }` lowers to `Image { source:
    /// "/path/img.png" }`. Slot-ref `source` also works (bare identifier).
    #[test]
    fn image_source_lowers_to_qml_source_attribute() {
        let m = component("X", vec![slot("photo-url", SlotType::Image, true)], vec![]);
        // String-literal source
        let l_str = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "Image".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "source".to_string(),
                    value: LayoutPropValue::String("/path/img.png".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let r_str = from_pipeline(&m, &l_str, &empty_style("X")).unwrap();
        assert!(r_str.output.contains("Image {"));
        assert!(r_str.output.contains("source: \"/path/img.png\""));

        // Slot-ref source
        let l_slot = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "Image".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "source".to_string(),
                    value: LayoutPropValue::SlotRef("photo-url".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let r_slot = from_pipeline(&m, &l_slot, &empty_style("X")).unwrap();
        assert!(r_slot.output.contains("source: photoUrl"));
    }

    #[test]
    fn spinner_icon_uses_native_busy_indicator_with_accessible_name() {
        let m = component(
            "Spinner",
            vec![slot("aria-label", SlotType::Text, false)],
            vec![],
        );
        let layout = LayoutDef {
            component_name: "Spinner".to_string(),
            root: LayoutNode {
                tag: "Icon".to_string(),
                part_name: None,
                props: vec![
                    LayoutProp {
                        name: "glyph".to_string(),
                        value: LayoutPropValue::String("spinner".to_string()),
                    },
                    LayoutProp {
                        name: "aria-label".to_string(),
                        value: LayoutPropValue::SlotRef("aria-label".to_string()),
                    },
                ],
                children: vec![],
            },
        };
        let output = from_pipeline(&m, &layout, &empty_style("Spinner"))
            .unwrap()
            .output;
        assert!(output.contains("import QtQuick.Controls"));
        assert!(output.contains("BusyIndicator {"));
        assert!(output.contains("running: true"));
        assert!(output.contains("Accessible.role: Accessible.ProgressBar"));
        assert!(
            output.contains("Accessible.name: (ariaLabel.length > 0 ? ariaLabel : \"Loading\")")
        );
    }

    #[test]
    fn semantic_icon_uses_accessible_native_label_mapping() {
        let m = component("Favorite", vec![], vec![]);
        let layout = LayoutDef {
            component_name: "Favorite".to_string(),
            root: LayoutNode {
                tag: "Icon".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "glyph".to_string(),
                    value: LayoutPropValue::String("favorite".to_string()),
                }],
                children: vec![],
            },
        };
        let output = from_pipeline(&m, &layout, &empty_style("Favorite"))
            .unwrap()
            .output;
        assert!(output.contains("function mosaicIconGlyph(name)"));
        assert!(output.contains("Label {"));
        assert!(output.contains("text: mosaicRoot.mosaicIconGlyph(\"favorite\")"));
        assert!(output.contains("Accessible.role: Accessible.StaticText"));
        assert!(output.contains("Accessible.name: \"favorite\""));
    }

    #[test]
    fn runtime_icon_switches_between_progress_and_semantic_label() {
        let m = component(
            "RuntimeIcon",
            vec![slot("icon-name", SlotType::Text, true)],
            vec![],
        );
        let layout = LayoutDef {
            component_name: "RuntimeIcon".to_string(),
            root: LayoutNode {
                tag: "Icon".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "glyph".to_string(),
                    value: LayoutPropValue::SlotRef("icon-name".to_string()),
                }],
                children: vec![],
            },
        };
        let output = from_pipeline(&m, &layout, &empty_style("RuntimeIcon"))
            .unwrap()
            .output;
        assert!(output.contains("property string mosaicGlyphName: iconName"));
        assert!(output.contains("BusyIndicator {"));
        assert!(output.contains("Label {"));
        assert!(output.contains("=== \"spinner\""));
        assert!(output.contains("!== \"spinner\""));
        assert!(output.contains(
            "property string mosaicAccessibleName: (String(iconName).trim().toLowerCase() === \"spinner\" ? \"Loading\" : String(iconName))"
        ));
    }

    // -------- UI39: Path kernel drawing primitive --------

    fn path_node(part: &str, kind: &str, coords: &[(&str, f64)]) -> LayoutNode {
        let mut props = vec![LayoutProp {
            name: "kind".to_string(),
            value: LayoutPropValue::Keyword(kind.to_string()),
        }];
        for (name, value) in coords {
            props.push(LayoutProp {
                name: name.to_string(),
                value: LayoutPropValue::Number(*value),
            });
        }
        LayoutNode {
            tag: "Path".to_string(),
            part_name: Some(part.to_string()),
            props,
            children: Vec::new(),
        }
    }

    fn style_with_part(component: &str, part: &str, props: Vec<(&str, &str)>) -> StyleDef {
        StyleDef {
            component_name: component.to_string(),
            parts: vec![PartStyle {
                name: part.to_string(),
                base: props.into_iter().map(|(n, v)| sp(n, v)).collect(),
                transitions: vec![],
                states: vec![],
            }],
        }
    }

    #[test]
    fn path_circle_lowers_to_rectangle_with_native_paint_props() {
        let m = component("MoonIcon", vec![], vec![]);
        let l = LayoutDef {
            component_name: "MoonIcon".to_string(),
            root: path_node("moon-disc", "circle", &[("cx", 17.0), ("cy", 17.0), ("r", 17.0)]),
        };
        let s = style_with_part(
            "MoonIcon",
            "moon-disc",
            vec![("background", "#b3a99c"), ("border-color", "#1a1714"), ("border-width", "1")],
        );
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        assert!(out.contains("Rectangle {"), "got:\n{out}");
        assert!(out.contains("width: 34"), "got:\n{out}");
        assert!(out.contains("height: 34"), "got:\n{out}");
        assert!(out.contains("x: 0"), "got:\n{out}");
        assert!(out.contains("y: 0"), "got:\n{out}");
        assert!(out.contains("radius: width / 2"), "got:\n{out}");
        // Rectangle's own color/border.color/border.width -- NOT a
        // fillColor/strokeColor remap, which only ShapePath needs.
        assert!(out.contains("color: \"#b3a99c\""), "got:\n{out}");
        assert!(out.contains("border.color: \"#1a1714\""), "got:\n{out}");
        assert!(out.contains("border.width: 1"), "got:\n{out}");
        assert!(!out.contains("import QtQuick.Shapes"), "got:\n{out}");
    }

    #[test]
    fn path_circle_offset_center_computes_position_from_radius() {
        let m = component("MoonIcon", vec![], vec![]);
        let l = LayoutDef {
            component_name: "MoonIcon".to_string(),
            root: path_node("moon-bite", "circle", &[("cx", 22.0), ("cy", 12.0), ("r", 17.0)]),
        };
        let out = from_pipeline(&m, &l, &empty_style("MoonIcon")).unwrap().output;
        // x = cx - r = 5, y = cy - r = -5
        assert!(out.contains("x: 5"), "got:\n{out}");
        assert!(out.contains("y: -5"), "got:\n{out}");
    }

    #[test]
    fn path_line_lowers_to_shape_path_and_needs_shapes_import() {
        let m = component("BarIcon", vec![], vec![]);
        let l = LayoutDef {
            component_name: "BarIcon".to_string(),
            root: path_node("bar-1", "line", &[("x1", 0.0), ("y1", 4.0), ("x2", 12.0), ("y2", 4.0)]),
        };
        let out = from_pipeline(&m, &l, &empty_style("BarIcon")).unwrap().output;
        assert!(out.contains("import QtQuick.Shapes"), "got:\n{out}");
        assert!(out.contains("Shape {"), "got:\n{out}");
        assert!(out.contains("ShapePath {"), "got:\n{out}");
        assert!(out.contains("startX: 0"), "got:\n{out}");
        assert!(out.contains("startY: 4"), "got:\n{out}");
        assert!(out.contains("PathLine { x: 12; y: 4 }"), "got:\n{out}");
        // No fill authored -> explicit transparent, not ShapePath's default
        // solid-black fill.
        assert!(out.contains("fillColor: \"transparent\""), "got:\n{out}");
    }

    #[test]
    fn path_curve_lowers_to_shape_path_quad_bezier() {
        let m = component("Connector", vec![], vec![]);
        let l = LayoutDef {
            component_name: "Connector".to_string(),
            root: path_node(
                "dependency-arrow",
                "curve",
                &[("x1", 0.0), ("y1", 0.0), ("cx", 10.0), ("cy", -8.0), ("x2", 20.0), ("y2", 0.0)],
            ),
        };
        let s = style_with_part("Connector", "dependency-arrow", vec![("border-color", "#1a1714"), ("border-width", "2")]);
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        assert!(out.contains("import QtQuick.Shapes"), "got:\n{out}");
        assert!(
            out.contains("PathQuad { x: 20; y: 0; controlX: 10; controlY: -8 }"),
            "got:\n{out}"
        );
        assert!(out.contains("strokeColor: \"#1a1714\""), "got:\n{out}");
        assert!(out.contains("strokeWidth: 2"), "got:\n{out}");
    }

    #[test]
    fn path_circle_kind_does_not_import_shapes() {
        // Precise import-gating check: a tree with ONLY a circle Path must
        // not pull in QtQuick.Shapes at all, since Rectangle needs no such
        // import -- confirms tree_needs_shapes_import distinguishes kinds,
        // not just tag presence.
        let m = component("Dot", vec![], vec![]);
        let l = LayoutDef {
            component_name: "Dot".to_string(),
            root: path_node("dot", "circle", &[("cx", 3.0), ("cy", 3.0), ("r", 3.0)]),
        };
        let out = from_pipeline(&m, &l, &empty_style("Dot")).unwrap().output;
        assert!(!out.contains("QtQuick.Shapes"), "got:\n{out}");
    }

    #[test]
    fn path_inside_stack_is_not_stretched_by_anchors_fill_parent() {
        // The crescent-moon worked example (UI39 §3): two differently-sized/
        // offset circles composited via Stack. Every OTHER Stack child gets
        // anchors.fill: parent (the Z-overlay contract); Path must not, or
        // its explicit x/y/width/height positioning would be destroyed.
        let m = component("MoonIcon", vec![], vec![]);
        let l = LayoutDef {
            component_name: "MoonIcon".to_string(),
            root: LayoutNode {
                tag: "Stack".to_string(),
                part_name: None,
                props: Vec::new(),
                children: vec![
                    path_node("moon-disc", "circle", &[("cx", 17.0), ("cy", 17.0), ("r", 17.0)]),
                    path_node("moon-bite", "circle", &[("cx", 22.0), ("cy", 12.0), ("r", 17.0)]),
                ],
            },
        };
        let out = from_pipeline(&m, &l, &empty_style("MoonIcon")).unwrap().output;
        assert!(
            !out.contains("anchors.fill: parent"),
            "Path children of a Stack must not be anchor-stretched, got:\n{out}"
        );
        assert_eq!(
            out.matches("Rectangle {").count(),
            2,
            "expected two circle Rectangles, got:\n{out}"
        );
    }

    #[test]
    fn path_missing_kind_is_a_clear_error() {
        let m = component("Foo", vec![], vec![]);
        let l = LayoutDef {
            component_name: "Foo".to_string(),
            root: LayoutNode {
                tag: "Path".to_string(),
                part_name: None,
                props: Vec::new(),
                children: Vec::new(),
            },
        };
        let err = from_pipeline(&m, &l, &empty_style("Foo")).unwrap_err();
        assert!(
            matches!(err, PipelineEmitError::UnknownPrimitive(ref t) if t.contains("kind")),
            "{err:?}"
        );
    }

    #[test]
    fn path_missing_coordinate_is_a_clear_error_not_a_default() {
        let m = component("Foo", vec![], vec![]);
        let l = LayoutDef {
            component_name: "Foo".to_string(),
            root: path_node("moon-disc", "circle", &[("cx", 17.0), ("cy", 17.0)]), // no r
        };
        let err = from_pipeline(&m, &l, &empty_style("Foo")).unwrap_err();
        assert!(
            matches!(err, PipelineEmitError::UnknownPrimitive(ref t) if t.contains('r')),
            "{err:?}"
        );
    }

    #[test]
    fn path_slot_bound_circle_centre_becomes_a_qml_binding() {
        // #16926: a bound centre was a compile error, so no data-driven
        // circle could render. QML bindings are JavaScript, so the authored
        // `cx - r` is written as a binding over the slot.
        let m = component("Foo", vec![slot("moon-x", SlotType::Number, true)], vec![]);
        let mut node = path_node("moon", "circle", &[("cy", 17.0), ("r", 17.0)]);
        node.props.push(LayoutProp {
            name: "cx".to_string(),
            value: LayoutPropValue::SlotRef("moon-x".to_string()),
        });
        let l = LayoutDef { component_name: "Foo".to_string(), root: node };
        let out = from_pipeline(&m, &l, &empty_style("Foo")).unwrap().output;
        assert!(out.contains("x: (isFinite(Number(mosaicRoot.moonX)) ? Number(mosaicRoot.moonX) : 0) - 17"), "{out}");
        assert!(out.contains("y: 17 - 17"), "{out}");
        assert!(out.contains("width: 34"), "a literal radius keeps a literal size: {out}");
    }

    #[test]
    fn path_line_binds_for_item_coordinates_and_sizes_with_math_max() {
        // SpiceWorkbench's waveform shape: each segment is a list element.
        let mut node = path_node("segment", "line", &[("y2", 188.0)]);
        for (name, expr) in [("x1", "segment[0]"), ("y1", " segment[1] "), ("x2", "segment[2]")] {
            node.props.push(LayoutProp {
                name: name.to_string(),
                value: LayoutPropValue::Expr(expr.to_string()),
            });
        }
        let m = component("Plot", vec![], vec![]);
        let l = LayoutDef { component_name: "Plot".to_string(), root: node };
        let out = from_pipeline(&m, &l, &empty_style("Plot")).unwrap().output;
        assert!(out.contains("startX: (isFinite(Number(segment[0])) ? Number(segment[0]) : 0)"), "{out}");
        assert!(out.contains("startY: (isFinite(Number(segment[1])) ? Number(segment[1]) : 0)"), "{out}");
        assert!(out.contains("PathLine { x: (isFinite(Number(segment[2])) ? Number(segment[2]) : 0); y: 188 }"), "{out}");
        assert!(out.contains("width: Math.max(0, (isFinite(Number(segment[0])) ? Number(segment[0]) : 0), (isFinite(Number(segment[2])) ? Number(segment[2]) : 0))"), "{out}");
        assert!(out.contains("height: Math.max(0, (isFinite(Number(segment[1])) ? Number(segment[1]) : 0), 188)"), "{out}");
    }

    #[test]
    fn path_bound_radius_is_floored_at_zero() {
        // A negative diameter is not a shape; a diverged value must not
        // reach `width`.
        let m = component("Foo", vec![], vec![]);
        let mut node = path_node("dot", "circle", &[("cx", 10.0), ("cy", 10.0)]);
        node.props.push(LayoutProp {
            name: "r".to_string(),
            value: LayoutPropValue::Expr("size".to_string()),
        });
        let l = LayoutDef { component_name: "Foo".to_string(), root: node };
        let out = from_pipeline(&m, &l, &empty_style("Foo")).unwrap().output;
        let r = "Math.max(0, (isFinite(Number(size)) ? Number(size) : 0))";
        assert!(out.contains(&format!("width: 2 * {r}")), "{out}");
        assert!(out.contains(&format!("x: 10 - {r}")), "{out}");
    }

    #[test]
    fn path_bound_coordinate_with_an_unsafe_slot_name_is_refused() {
        let m = component("Foo", vec![], vec![]);
        let mut node = path_node("moon", "circle", &[("cy", 1.0), ("r", 1.0)]);
        node.props.push(LayoutProp {
            name: "cx".to_string(),
            value: LayoutPropValue::SlotRef("x); evil(".to_string()),
        });
        let l = LayoutDef { component_name: "Foo".to_string(), root: node };
        let err = from_pipeline(&m, &l, &empty_style("Foo")).unwrap_err();
        assert!(matches!(err, PipelineEmitError::UnsafeSlotName(_)), "{err:?}");
    }

    #[test]
    fn path_arc_kind_is_a_named_stretch_goal_not_a_generic_error() {
        let m = component("Foo", vec![], vec![]);
        let l = LayoutDef {
            component_name: "Foo".to_string(),
            root: path_node(
                "ring-segment",
                "arc",
                &[("cx", 10.0), ("cy", 10.0), ("r", 8.0), ("start-angle", 0.0), ("end-angle", 90.0)],
            ),
        };
        let err = from_pipeline(&m, &l, &empty_style("Foo")).unwrap_err();
        assert!(
            matches!(err, PipelineEmitError::UnknownPrimitive(ref t) if t.contains("arc") && t.contains("not yet supported")),
            "{err:?}"
        );
    }

    // -------- Test 11: Spacer carries fillWidth + fillHeight --------

    /// A `Spacer` lowers to an `Item` with `Layout.fillWidth: true` and
    /// `Layout.fillHeight: true` — the layout primitive uses whichever
    /// matches its growth axis.
    #[test]
    fn spacer_lowers_to_layout_filled_item() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "Spacer".to_string(),
                part_name: None,
                props: Vec::new(),
                children: Vec::new(),
            },
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(result.output.contains("Layout.fillWidth: true"));
        assert!(result.output.contains("Layout.fillHeight: true"));
    }

    // -------- Test 12: Divider lowers to a thin Rectangle --------

    /// A `Divider` lowers to a 1-pixel `Rectangle` with a neutral grey
    /// colour, taking the full width of its parent layout.
    #[test]
    fn divider_lowers_to_one_px_rectangle() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "Divider".to_string(),
                part_name: None,
                props: Vec::new(),
                children: Vec::new(),
            },
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(result.output.contains("Rectangle {"));
        assert!(result.output.contains("height: 1"));
        assert!(result.output.contains("color: \"#888\""));
        assert!(result.output.contains("Layout.fillWidth: true"));
    }

    // -------- Test 13: nested Row/Column tree --------

    /// Containers nest: `Column { Row { Text { content: "Hi" } } }`
    /// emits `ColumnLayout { RowLayout { Text { text: "Hi" } } }` with
    /// monotonically increasing indentation. Verify both the elements
    /// and the source-order containment by string position.
    #[test]
    fn nested_containers_emit_indented_qml_tree() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "Column".to_string(),
                part_name: None,
                props: Vec::new(),
                children: vec![LayoutNode {
                    tag: "Row".to_string(),
                    part_name: None,
                    props: Vec::new(),
                    children: vec![LayoutNode {
                        tag: "Text".to_string(),
                        part_name: None,
                        props: vec![LayoutProp {
                            name: "content".to_string(),
                            value: LayoutPropValue::String("Hi".to_string()),
                        }],
                        children: Vec::new(),
                    }],
                }],
            },
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        let col = result.output.find("ColumnLayout {").expect("ColumnLayout");
        let row = result.output.find("RowLayout {").expect("RowLayout");
        let txt = result.output.find("Text {").expect("Text");
        assert!(
            col < row && row < txt,
            "nesting order broken in:\n{}",
            result.output
        );
        assert!(result.output.contains("text: \"Hi\""));
    }

    // -------- Test 14: name-mismatch error --------

    /// When the mosmodel component name and the moslayout component name
    /// disagree, the emitter returns
    /// `PipelineEmitError::ComponentNameMismatch` rather than producing
    /// output. This is almost always a manifest authoring error.
    #[test]
    fn name_mismatch_between_iface_and_layout_errors() {
        let m = component("Foo", vec![], vec![]);
        let l = single_box_layout("Bar");
        let s = empty_style("Foo");
        let err = from_pipeline(&m, &l, &s).expect_err("should error on mismatch");
        match err {
            PipelineEmitError::ComponentNameMismatch {
                mosmodel,
                moslayout,
            } => {
                assert_eq!(mosmodel, "Foo");
                assert_eq!(moslayout, "Bar");
            }
            other => panic!("expected ComponentNameMismatch, got {other:?}"),
        }
    }

    /// UI23 rule L2 comes first: a layout for another component that also
    /// has a bad `font-size`, or a variant that cannot name a QML type, is
    /// reported as the wrong component.
    #[test]
    fn name_mismatch_is_reported_before_typography_and_variant_errors() {
        let m = component("Foo", vec![], vec![]);
        let s = empty_style("Foo");
        let mut l = single_box_layout("Foo");
        l.root.props.push(LayoutProp {
            name: "font-size".into(),
            value: LayoutPropValue::Number(-1.0),
        });
        // The controls: under matching names each fault is reported.
        let err = from_pipeline(&m, &l, &s).expect_err("bad font-size");
        assert!(
            matches!(err, PipelineEmitError::InvalidTypography(_)),
            "got {err:?}"
        );
        let err = from_pipeline_variant(&m, &l, &s, "a b").expect_err("bad variant");
        assert!(
            matches!(err, PipelineEmitError::InvalidLayoutVariant(_)),
            "got {err:?}"
        );

        l.component_name = "Bar".into();
        for result in [
            from_pipeline(&m, &l, &s),
            from_pipeline_variant(&m, &l, &s, "touch"),
            from_pipeline_variant(&m, &l, &s, "a b"),
        ] {
            let err = result.expect_err("wrong component");
            assert!(
                matches!(err, PipelineEmitError::ComponentNameMismatch { .. }),
                "got {err:?}"
            );
        }
    }

    /// A variant refusal repeats neither name raw nor at full length.
    #[test]
    fn a_variant_refusal_echoes_both_names_bounded_and_escaped() {
        let hostile = format!("\u{1b}\n{}", "A".repeat(100_000));
        let m = component(&hostile, vec![], vec![]);
        let l = single_box_layout(&hostile);
        let s = empty_style("Foo");
        for variant in [hostile.as_str(), "touch_"] {
            let text = from_pipeline_variant(&m, &l, &s, variant)
                .expect_err("unusable variant")
                .to_string();
            assert!(text.contains("cannot name a QML type"), "{text}");
            assert!(text.len() < 500, "{}", text.len());
            assert!(!text.chars().any(char::is_control), "{text:?}");
        }
    }

    // -------- Test 15: unknown-primitive error --------

    /// A moslayout node with a tag that is not in the supported primitive
    /// table is rejected with `UnknownPrimitive`. We do NOT silently fall
    /// back to a default `Item` — that would lose layout semantics.
    #[test]
    fn unknown_primitive_yields_clear_error() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "WhatIsThis".to_string(),
                part_name: None,
                props: Vec::new(),
                children: Vec::new(),
            },
        };
        let err =
            from_pipeline(&m, &l, &empty_style("X")).expect_err("unknown primitive must error");
        assert!(matches!(err, PipelineEmitError::UnknownPrimitive(_)));
    }

    // -------- Test 16: version --------

    /// The crate is at `0.2.0`. A trivial test, but it pairs with the
    /// CHANGELOG entry: tag bumps in the changelog without a matching
    /// `version` bump in `Cargo.toml` get caught here.
    #[test]
    fn version_is_0_2_0() {
        assert_eq!(env!("CARGO_PKG_VERSION"), "0.2.0");
    }

    // -------- Test 17: imports always come before the Item --------

    /// Structural invariant: both `import` lines must appear before the
    /// root `Item {` opener. QML's parser tolerates blank lines between
    /// imports and the root element, but rejects imports *after* the
    /// root.
    #[test]
    fn imports_precede_root_item() {
        let m = component("X", vec![], vec![]);
        let result = from_pipeline(&m, &single_box_layout("X"), &empty_style("X")).unwrap();
        let qq = result.output.find("import QtQuick").expect("qtquick");
        let qql = result
            .output
            .find("import QtQuick.Layouts")
            .expect("qtquick.layouts");
        let item = result.output.find("Item {").expect("Item");
        assert!(qq < item && qql < item, "imports must precede Item");
    }

    // =================================================================
    // UI29 primitive kernel (U29-K-qt): Stack, HostInput, HostButton,
    // HostScroll, HostTable. The remaining two primitives — `If` and
    // `For` — wait on the U29-G1..U29-G2 grammar work and are not
    // covered here.
    // =================================================================

    // -------- Test 18: Stack lowers to Item with child anchors --------

    /// UI29 §3 / §4: `Stack` is a Z-axis overlay container. QML has no
    /// dedicated `ZStack`; the idiomatic shape is an `Item` whose
    /// children each set `anchors.fill: parent`. Verifies the wrapper
    /// is an `Item` and each child block carries the anchor line.
    #[test]
    fn stack_lowers_to_item_with_anchors_fill_on_children() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "Stack".to_string(),
                part_name: None,
                props: Vec::new(),
                children: vec![
                    LayoutNode {
                        tag: "Box".to_string(),
                        part_name: None,
                        props: Vec::new(),
                        children: Vec::new(),
                    },
                    LayoutNode {
                        tag: "Text".to_string(),
                        part_name: None,
                        props: vec![LayoutProp {
                            name: "content".to_string(),
                            value: LayoutPropValue::String("overlay".to_string()),
                        }],
                        children: Vec::new(),
                    },
                ],
            },
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        // Stack wrapper is an `Item` (the root Item already exists; we
        // expect *another* `Item {` for the Stack itself plus one for
        // the Box child).
        let item_count = result.output.matches("Item {").count();
        assert!(
            item_count >= 3,
            "expected root Item + Stack Item + Box Item, got:\n{}",
            result.output
        );
        // Each child must carry `anchors.fill: parent` — there are two
        // children so we expect exactly two occurrences.
        let anchor_count = result.output.matches("anchors.fill: parent").count();
        assert_eq!(
            anchor_count, 2,
            "expected 2 anchors.fill, got {anchor_count} in:\n{}",
            result.output
        );
    }

    // -------- Test 19: HostInput with value + read-only --------

    /// `HostInput` with both a `value: slot:` and `read-only: slot:`
    /// prop emits `TextInput { text: <camel>; readOnly: <camel> }`. The
    /// slot refs become bare identifier bindings (no quotes).
    #[test]
    fn host_input_with_value_and_read_only_emits_textinput() {
        let m = component(
            "X",
            vec![
                slot("user-text", SlotType::Text, true),
                slot("locked", SlotType::Bool, false),
            ],
            vec![],
        );
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostInput".to_string(),
                part_name: Some("address-input".to_string()),
                props: vec![
                    LayoutProp {
                        name: "value".to_string(),
                        value: LayoutPropValue::SlotRef("user-text".to_string()),
                    },
                    LayoutProp {
                        name: "read-only".to_string(),
                        value: LayoutPropValue::SlotRef("locked".to_string()),
                    },
                ],
                children: Vec::new(),
            },
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("TextInput {"),
            "missing TextInput in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("objectName: \"address-input\""),
            "missing part-backed object name in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("text: userText"),
            "missing text binding in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("readOnly: locked"),
            "missing readOnly binding in:\n{}",
            result.output
        );
    }

    #[test]
    fn host_input_accessible_name_lowers_literal_and_slot_values() {
        let m = component(
            "X",
            vec![slot("spoken-title", SlotType::Text, true)],
            vec![],
        );
        for (value, expected) in [
            (
                LayoutPropValue::String("Task name".into()),
                "Accessible.name: \"Task name\"",
            ),
            (
                LayoutPropValue::SlotRef("spoken-title".into()),
                "Accessible.name: spokenTitle",
            ),
        ] {
            let l = LayoutDef {
                component_name: "X".into(),
                root: LayoutNode {
                    tag: "HostInput".into(),
                    part_name: None,
                    props: vec![LayoutProp {
                        name: "a11y-label".into(),
                        value,
                    }],
                    children: vec![],
                },
            };
            let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
            assert!(out.contains(expected), "expected {expected} in:\n{out}");
        }
    }

    #[test]
    fn host_input_with_placeholder_string_emits_textfield_placeholder() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostInput".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "placeholder".to_string(),
                    value: LayoutPropValue::String("Search cards".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("TextField {"),
            "placeholder-backed HostInput must lower to TextField:\n{}",
            result.output
        );
        assert!(
            result.output.contains("placeholderText: \"Search cards\""),
            "missing placeholderText in:\n{}",
            result.output
        );
        assert!(
            !result.output.contains("// placeholder:"),
            "placeholder should render, not remain a comment:\n{}",
            result.output
        );
    }

    #[test]
    fn host_input_with_placeholder_slot_emits_placeholder_binding() {
        let m = component(
            "X",
            vec![slot("search-placeholder", SlotType::Text, true)],
            vec![],
        );
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostInput".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "placeholder".to_string(),
                    value: LayoutPropValue::SlotRef("search-placeholder".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("TextField {"),
            "slot placeholder HostInput must lower to TextField:\n{}",
            result.output
        );
        assert!(
            result.output.contains("placeholderText: searchPlaceholder"),
            "missing slot placeholder binding in:\n{}",
            result.output
        );
    }

    #[test]
    fn legacy_multiline_input_emits_native_text_area() {
        let m = component(
            "Notes",
            vec![slot("body-value", SlotType::Text, true)],
            vec![emit_decl(
                "onBodyChange",
                vec![param("value", EmitPayloadType::Text)],
            )],
        );
        let l = LayoutDef {
            component_name: "Notes".to_string(),
            root: LayoutNode {
                tag: "Input".to_string(),
                part_name: Some("notes-body-input".to_string()),
                props: vec![
                    LayoutProp {
                        name: "value".to_string(),
                        value: LayoutPropValue::SlotRef("body-value".to_string()),
                    },
                    LayoutProp {
                        name: "placeholder".to_string(),
                        value: LayoutPropValue::String("Write something…".to_string()),
                    },
                    LayoutProp {
                        name: "multiline".to_string(),
                        value: LayoutPropValue::Keyword("true".to_string()),
                    },
                    LayoutProp {
                        name: "onChange".to_string(),
                        value: LayoutPropValue::EmitRef("onBodyChange".to_string()),
                    },
                    LayoutProp {
                        name: "onCommit".to_string(),
                        value: LayoutPropValue::EmitRef("onBodyChange".to_string()),
                    },
                ],
                children: Vec::new(),
            },
        };

        let result = from_pipeline(&m, &l, &empty_style("Notes")).unwrap();
        assert!(result.output.contains("import QtQuick.Controls"));
        assert!(result.output.contains("TextArea {"));
        assert!(result.output.contains("objectName: \"notes-body-input\""));
        assert!(result.output.contains("text: bodyValue"));
        assert!(result
            .output
            .contains("placeholderText: \"Write something…\""));
        assert!(result
            .output
            .contains("Accessible.name: \"Write something…\""));
        assert!(result.output.contains("onTextChanged: bodyChange(text)"));
        assert!(
            !result.output.contains("onAccepted:"),
            "TextArea Enter must insert a newline rather than commit:\n{}",
            result.output
        );
        // UI25 §4: Ctrl/Cmd+Enter commits instead, with the text payload the
        // one-parameter signal declares.
        assert!(
            result.output.contains(QT_MOD_ENTER_COMMIT_BODY_CHANGE),
            "TextArea must commit on Ctrl/Cmd+Enter:\n{}",
            result.output
        );
    }

    /// The `Keys.onPressed` line a multiline field with
    /// `onCommit: emit: onBodyChange` (one text parameter) must carry.
    const QT_MOD_ENTER_COMMIT_BODY_CHANGE: &str = "Keys.onPressed: function(event) { if ((event.key === Qt.Key_Return || event.key === Qt.Key_Enter) && (event.modifiers & (Qt.ControlModifier | Qt.MetaModifier))) { bodyChange(text); event.accepted = true } }";

    /// #15930 — the kernel `HostInput` honours `multiline: true` with the
    /// same native `TextArea` the legacy `Input` gets. Qt hard-wired the
    /// HostInput path to single-line, so the note-type editor's card
    /// templates were one-line `TextField`s here.
    #[test]
    fn a_multiline_host_input_emits_native_text_area() {
        let m = component(
            "Editor",
            vec![
                slot("front-template", SlotType::Text, true),
                slot("front-label", SlotType::Text, true),
            ],
            vec![
                emit_decl("onFrontChange", vec![param("value", EmitPayloadType::Text)]),
                emit_decl("onSave", vec![]),
            ],
        );
        let prop = |name: &str, value: LayoutPropValue| LayoutProp {
            name: name.to_string(),
            value,
        };
        let l = LayoutDef {
            component_name: "Editor".to_string(),
            root: LayoutNode {
                tag: "HostInput".to_string(),
                part_name: Some("front-template-input".to_string()),
                props: vec![
                    prop("value", LayoutPropValue::SlotRef("front-template".to_string())),
                    prop("multiline", LayoutPropValue::Keyword("true".to_string())),
                    prop("a11y-label", LayoutPropValue::SlotRef("front-label".to_string())),
                    prop("onChange", LayoutPropValue::EmitRef("onFrontChange".to_string())),
                    prop("onCommit", LayoutPropValue::EmitRef("onSave".to_string())),
                ],
                children: Vec::new(),
            },
        };

        let out = from_pipeline(&m, &l, &empty_style("Editor")).unwrap().output;
        // No placeholder here, so only `multiline` can pull in the import
        // `TextArea` needs; without it QML refuses to load the file.
        assert!(out.contains("import QtQuick.Controls"), "got:\n{out}");
        assert!(out.contains("TextArea {"), "got:\n{out}");
        assert!(!out.contains("TextField {"), "got:\n{out}");
        assert!(!out.contains("TextInput {"), "got:\n{out}");
        assert!(out.contains("objectName: \"front-template-input\""), "got:\n{out}");
        assert!(out.contains("text: frontTemplate"), "got:\n{out}");
        assert!(out.contains("Accessible.name: frontLabel"), "got:\n{out}");
        assert!(out.contains("onTextChanged: frontChange(text)"), "got:\n{out}");
        assert!(
            !out.contains("onAccepted:"),
            "TextArea Enter must insert a newline rather than commit:\n{out}"
        );
        // UI25 §4: the commit key of a text area is Ctrl+Enter, or Cmd+Enter
        // on macOS. Qt maps Cmd to ControlModifier and Ctrl to MetaModifier
        // there, so the handler accepts either. `onSave` is parameterless.
        assert!(
            out.contains(
                "Keys.onPressed: function(event) { if ((event.key === Qt.Key_Return || event.key === Qt.Key_Enter) && (event.modifiers & (Qt.ControlModifier | Qt.MetaModifier))) { save(); event.accepted = true } }"
            ),
            "TextArea must commit on Ctrl/Cmd+Enter:\n{out}"
        );
    }

    /// A single-line field keeps `onAccepted` (bare Enter) and gets no
    /// modifier-key handler.
    #[test]
    fn a_single_line_host_input_still_commits_on_accepted() {
        let m = component("Editor", vec![], vec![emit_decl("onSave", vec![])]);
        let l = LayoutDef {
            component_name: "Editor".to_string(),
            root: LayoutNode {
                tag: "HostInput".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "onCommit".to_string(),
                    value: LayoutPropValue::EmitRef("onSave".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let out = from_pipeline(&m, &l, &empty_style("Editor")).unwrap().output;
        assert!(out.contains("onAccepted: save()"), "got:\n{out}");
        assert!(!out.contains("Keys.onPressed"), "got:\n{out}");
    }

    #[test]
    fn a_labelled_multiline_input_names_itself_once() {
        // J3b-pre (#14416): with both `a11y-label` and a `placeholder`, the
        // placeholder fallback wrote a second `Accessible.name` — a duplicate
        // property assignment, which qmlcachegen rejects.
        let m = component("Draft", vec![slot("body", SlotType::Text, true)], vec![]);
        let l = LayoutDef {
            component_name: "Draft".to_string(),
            root: LayoutNode {
                tag: "Input".to_string(),
                part_name: None,
                props: vec![
                    LayoutProp {
                        name: "value".to_string(),
                        value: LayoutPropValue::SlotRef("body".to_string()),
                    },
                    LayoutProp {
                        name: "placeholder".to_string(),
                        value: LayoutPropValue::String("Write…".to_string()),
                    },
                    LayoutProp {
                        name: "a11y-label".to_string(),
                        value: LayoutPropValue::String("Entry body".to_string()),
                    },
                    LayoutProp {
                        name: "multiline".to_string(),
                        value: LayoutPropValue::Keyword("true".to_string()),
                    },
                ],
                children: Vec::new(),
            },
        };
        let out = from_pipeline(&m, &l, &empty_style("Draft")).unwrap().output;
        assert_eq!(out.matches("Accessible.name:").count(), 1, "one name:\n{out}");
        assert!(out.contains("Accessible.name: \"Entry body\""), "the authored name wins:\n{out}");
        assert!(out.contains("placeholderText: \"Write…\""));
    }

    #[test]
    fn legacy_single_line_input_reuses_native_host_input_lowering() {
        let m = component("Search", vec![], vec![]);
        let l = LayoutDef {
            component_name: "Search".to_string(),
            root: LayoutNode {
                tag: "Input".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "placeholder".to_string(),
                    value: LayoutPropValue::String("Search".to_string()),
                }],
                children: Vec::new(),
            },
        };

        let result = from_pipeline(&m, &l, &empty_style("Search")).unwrap();
        assert!(result.output.contains("import QtQuick.Controls"));
        assert!(result.output.contains("TextField {"));
        assert!(result.output.contains("placeholderText: \"Search\""));
        assert!(!result.output.contains("TextArea {"));
    }

    // -------- Test 20a: HostInput onCommit (parameterless signal) --------

    /// `onCommit: emit: onSubmit` where `onSubmit` is declared
    /// parameterless lowers to `onAccepted: submit()` — QML signals
    /// are arity-strict, so a parameterless signal must be invoked
    /// with no args.  This is the shape used by the VisiCalc
    /// `FormulaBar`'s `onCommit ;` declaration; the prior version
    /// of the emitter unconditionally passed `(text)` and produced
    /// "too many arguments" at runtime.
    #[test]
    fn host_input_on_commit_parameterless_emits_no_args() {
        let m = component("X", vec![], vec![emit_decl("onSubmit", vec![])]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostInput".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "onCommit".to_string(),
                    value: LayoutPropValue::EmitRef("onSubmit".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("onAccepted: submit()"),
            "missing parameterless onAccepted in:\n{}",
            result.output
        );
        assert!(
            !result.output.contains("onAccepted: submit(text)"),
            "should NOT pass text to a zero-arity signal:\n{}",
            result.output
        );
    }

    // -------- Test 20b: HostInput onCommit (one-param signal) --------

    /// When the signal declares one parameter
    /// (e.g. `emit onSubmit ( value : text )`), the codegen passes
    /// `text` — QML's `TextInput.text` is in scope inside the
    /// signal handler.  Mirrors the React backend's
    /// `(e) => emit({value: e.target.value})` pattern.
    #[test]
    fn host_input_on_commit_one_param_passes_text() {
        let m = component(
            "X",
            vec![],
            vec![emit_decl(
                "onSubmit",
                vec![param("value", EmitPayloadType::Text)],
            )],
        );
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostInput".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "onCommit".to_string(),
                    value: LayoutPropValue::EmitRef("onSubmit".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("onAccepted: submit(text)"),
            "missing onAccepted: submit(text) in:\n{}",
            result.output
        );
    }

    // -------- Test 20c: HostInput onChange (one-param signal) --------

    /// Matches the VisiCalc `FormulaBar` shape:
    /// `emit onFormulaChange ( value : text ) ;` plus
    /// `HostInput { onChange: emit: onFormulaChange }`.  Must lower
    /// to `onTextChanged: formulaChange(text)` — invoking with no
    /// args would error "Insufficient arguments" at runtime.
    #[test]
    fn host_input_on_change_one_param_passes_text() {
        let m = component(
            "X",
            vec![],
            vec![emit_decl(
                "onFormulaChange",
                vec![param("value", EmitPayloadType::Text)],
            )],
        );
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostInput".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "onChange".to_string(),
                    value: LayoutPropValue::EmitRef("onFormulaChange".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("onTextChanged: formulaChange(text)"),
            "missing onTextChanged: formulaChange(text) in:\n{}",
            result.output
        );
    }

    // -------- Tests 20d–20g: extend signal-arity respect to other host emitters --------

    /// HostButton's `onTap` carries no payload by Qt convention
    /// (`Button.clicked()` has no parameters).  Authors who declare
    /// a parameterless `emit onTap ;` get `onClicked: x()` — verify
    /// no extra args slip in.
    #[test]
    fn host_button_on_tap_parameterless_emits_no_args() {
        let m = component("X", vec![], vec![emit_decl("onTap", vec![])]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostButton".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "onTap".to_string(),
                    value: LayoutPropValue::EmitRef("onTap".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(r.output.contains("onClicked: tap()"));
        assert!(!r.output.contains("onClicked: tap(text)"));
    }

    /// A signal whose name is a member of the control it is called from would
    /// resolve to that member, not the root's signal: `onClicked: toggle(i)` in a
    /// Button calls `Button.toggle()`. Such names get the `mosaicEmit…` spelling
    /// (the toolkit's Accordion/Select/DropdownMenu and ChecklistRun hit this).
    #[test]
    fn signals_named_like_control_members_are_renamed() {
        let interface = component(
            "X",
            vec![],
            vec![
                emit_decl("onToggle", vec![]),
                emit_decl("onClick", vec![]),
                emit_decl("onUndo", vec![]),
                emit_decl("onClear", vec![]),
                emit_decl("onToggleTask", vec![]),
            ],
        );
        let button = |emit: &str| LayoutNode {
            tag: "HostButton".to_string(),
            part_name: None,
            props: vec![lp("onClick", LayoutPropValue::EmitRef(emit.to_string()))],
            children: vec![],
        };
        let input = |emit: &str| LayoutNode {
            tag: "HostInput".to_string(),
            part_name: None,
            props: vec![lp("onCommit", LayoutPropValue::EmitRef(emit.to_string()))],
            children: vec![],
        };
        let root = LayoutNode {
            tag: "Column".to_string(),
            part_name: None,
            props: vec![],
            children: vec![
                button("onToggle"),
                button("onClick"),
                button("onUndo"),
                input("onClear"),
                button("onToggleTask"),
            ],
        };
        let names = allocate_qml_signal_names(&interface, &emit_call_scopes(&root)).unwrap();
        assert_eq!(names["onToggle"], "mosaicEmitToggle", "Button.toggle()");
        assert_eq!(names["onClick"], "mosaicEmitClick", "Button.click()");
        assert_eq!(names["onClear"], "mosaicEmitClear", "TextField.clear()");
        // Only real clashes are renamed: a Button has no undo(), and hosts
        // connect to such signals by name (Engram's `undo`).
        assert_eq!(names["onUndo"], "undo");
        assert_eq!(names["onToggleTask"], "toggleTask");
    }

    #[test]
    fn host_button_on_click_parameterless_emits_no_args() {
        let m = component("X", vec![], vec![emit_decl("onClick", vec![])]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostButton".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "onClick".to_string(),
                    value: LayoutPropValue::EmitRef("onClick".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(r.output.contains("onClicked: mosaicEmitClick()"));
        assert!(!r.output.contains("onClicked: mosaicEmitClick(text)"));
    }

    /// UI29-2 §2.1.1: in a `For`, an `( index : number )` `onToggle` gets the
    /// row index, and a row expression drives `checked` by truthiness.
    #[test]
    fn host_checkbox_inside_indexed_for_dispatches_index_payload() {
        let m = component(
            "Checklist",
            vec![slot(
                "items",
                SlotType::List(Box::new(ListInnerType::Text)),
                true,
            )],
            vec![emit_decl(
                "onToggle",
                vec![param("index", EmitPayloadType::Number)],
            )],
        );
        let l = LayoutDef {
            component_name: "Checklist".to_string(),
            root: LayoutNode {
                tag: "Column".to_string(),
                part_name: None,
                props: Vec::new(),
                children: vec![LayoutNode {
                    tag: "For".to_string(),
                    part_name: None,
                    props: vec![
                        lp("each", LayoutPropValue::SlotRef("items".to_string())),
                        lp("as", LayoutPropValue::Keyword("item".to_string())),
                        lp("index", LayoutPropValue::Keyword("i".to_string())),
                    ],
                    children: vec![LayoutNode {
                        tag: "HostCheckbox".to_string(),
                        part_name: None,
                        props: vec![
                            lp("checked", LayoutPropValue::Expr("item".to_string())),
                            lp("label", LayoutPropValue::Expr("item".to_string())),
                            lp("onToggle", LayoutPropValue::EmitRef("onToggle".to_string())),
                        ],
                        children: Vec::new(),
                    }],
                }],
            },
        };
        let r = from_pipeline(&m, &l, &empty_style("Checklist")).unwrap();
        assert!(
            r.output.contains("checked: Boolean(item)"),
            "expected the row expression to drive the box, got:\n{}",
            r.output
        );
        assert!(
            r.output.contains("onToggled: mosaicEmitToggle(i)"),
            "expected the checkbox to dispatch the row index, got:\n{}",
            r.output
        );
    }

    #[test]
    fn host_button_inside_indexed_for_dispatches_index_payload() {
        let m = component(
            "ListGroup",
            vec![slot(
                "items",
                SlotType::List(Box::new(ListInnerType::Text)),
                true,
            )],
            vec![emit_decl(
                "onSelect",
                vec![param("index", EmitPayloadType::Number)],
            )],
        );
        let l = LayoutDef {
            component_name: "ListGroup".to_string(),
            root: LayoutNode {
                tag: "Column".to_string(),
                part_name: None,
                props: Vec::new(),
                children: vec![LayoutNode {
                    tag: "For".to_string(),
                    part_name: None,
                    props: vec![
                        lp("each", LayoutPropValue::SlotRef("items".to_string())),
                        lp("as", LayoutPropValue::Keyword("item".to_string())),
                        lp("index", LayoutPropValue::Keyword("i".to_string())),
                    ],
                    children: vec![LayoutNode {
                        tag: "HostButton".to_string(),
                        part_name: None,
                        props: vec![
                            lp("label", LayoutPropValue::Keyword("item".to_string())),
                            lp("a11y-label", LayoutPropValue::Expr("item".to_string())),
                            lp("onClick", LayoutPropValue::EmitRef("onSelect".to_string())),
                        ],
                        children: Vec::new(),
                    }],
                }],
            },
        };
        let r = from_pipeline(&m, &l, &empty_style("ListGroup")).unwrap();
        assert!(r.output.contains("property int i: index"));
        assert!(
            r.output.contains("onClicked: select(i)"),
            "expected HostButton to dispatch index payload, got:\n{}",
            r.output
        );
        assert!(
            r.output.contains("text: item"),
            "expected HostButton label to use For item binding, got:\n{}",
            r.output
        );
        assert!(
            // An empty name falls back to the button text (#15427).
            r.output.contains("Accessible.name: (item) || text"),
            "expected HostButton accessible name to use the For expression, got:\n{}",
            r.output
        );
    }

    #[test]
    fn host_button_inside_kebab_named_for_camel_cases_payload_bindings() {
        let m = component(
            "NoteEditor",
            vec![slot(
                "note-type-names",
                SlotType::List(Box::new(ListInnerType::Text)),
                true,
            )],
            vec![emit_decl(
                "onSelectNoteType",
                vec![param("index", EmitPayloadType::Number)],
            )],
        );
        let l = LayoutDef {
            component_name: "NoteEditor".to_string(),
            root: LayoutNode {
                tag: "Column".to_string(),
                part_name: None,
                props: Vec::new(),
                children: vec![LayoutNode {
                    tag: "For".to_string(),
                    part_name: None,
                    props: vec![
                        lp(
                            "each",
                            LayoutPropValue::SlotRef("note-type-names".to_string()),
                        ),
                        lp("as", LayoutPropValue::Keyword("note-type".to_string())),
                        lp(
                            "index",
                            LayoutPropValue::Keyword("note-type-index".to_string()),
                        ),
                    ],
                    children: vec![LayoutNode {
                        tag: "HostButton".to_string(),
                        part_name: None,
                        props: vec![
                            lp("label", LayoutPropValue::Keyword("note-type".to_string())),
                            lp(
                                "onClick",
                                LayoutPropValue::EmitRef("onSelectNoteType".to_string()),
                            ),
                        ],
                        children: Vec::new(),
                    }],
                }],
            },
        };

        let r = from_pipeline(&m, &l, &empty_style("NoteEditor")).unwrap();
        assert!(r.output.contains("property var noteType: modelData"));
        assert!(r.output.contains("property int noteTypeIndex: index"));
        assert!(
            r.output
                .contains("onClicked: selectNoteType(noteTypeIndex)"),
            "expected HostButton to dispatch camelCased index payload, got:\n{}",
            r.output
        );
        assert!(
            r.output.contains("text: noteType"),
            "expected HostButton label to use camelCased item binding, got:\n{}",
            r.output
        );
    }

    #[test]
    fn host_button_inside_for_dispatches_text_item_payload() {
        let m = component(
            "SelectMenu",
            vec![slot(
                "options",
                SlotType::List(Box::new(ListInnerType::Text)),
                true,
            )],
            vec![emit_decl(
                "onChange",
                vec![param("value", EmitPayloadType::Text)],
            )],
        );
        let l = LayoutDef {
            component_name: "SelectMenu".to_string(),
            root: LayoutNode {
                tag: "Column".to_string(),
                part_name: None,
                props: Vec::new(),
                children: vec![LayoutNode {
                    tag: "For".to_string(),
                    part_name: None,
                    props: vec![
                        lp("each", LayoutPropValue::SlotRef("options".to_string())),
                        lp("as", LayoutPropValue::Keyword("option".to_string())),
                    ],
                    children: vec![LayoutNode {
                        tag: "HostButton".to_string(),
                        part_name: None,
                        props: vec![
                            lp("label", LayoutPropValue::Keyword("option".to_string())),
                            lp("onClick", LayoutPropValue::EmitRef("onChange".to_string())),
                        ],
                        children: Vec::new(),
                    }],
                }],
            },
        };
        let r = from_pipeline(&m, &l, &empty_style("SelectMenu")).unwrap();
        assert!(
            r.output.contains("onClicked: change(option)"),
            "expected HostButton to dispatch item payload, got:\n{}",
            r.output
        );
        assert!(
            r.output.contains("text: option"),
            "expected HostButton label to use For item binding, got:\n{}",
            r.output
        );
    }

    /// HostCheckbox's `onToggle` invocation must follow the
    /// signal's declared arity.  Parameterless → `onToggled: x()`.
    #[test]
    fn host_checkbox_on_toggle_parameterless_emits_no_args() {
        let m = component("X", vec![], vec![emit_decl("onToggle", vec![])]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostCheckbox".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "onToggle".to_string(),
                    value: LayoutPropValue::EmitRef("onToggle".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            r.output.contains("onToggled: mosaicEmitToggle()"),
            "missing onToggled: mosaicEmitToggle() in:\n{}",
            r.output
        );
        assert!(!r.output.contains("onToggled: mosaicEmitToggle(checked)"));
    }

    /// HostCheckbox with a one-param signal still emits the
    /// `checked` payload (the QML signal-handler scope's natural
    /// boolean).
    #[test]
    fn host_checkbox_on_toggle_one_param_passes_checked() {
        let m = component(
            "X",
            vec![],
            vec![emit_decl(
                "onToggle",
                vec![param("value", EmitPayloadType::Bool)],
            )],
        );
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostCheckbox".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "onToggle".to_string(),
                    value: LayoutPropValue::EmitRef("onToggle".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(r.output.contains("onToggled: mosaicEmitToggle(checked)"));
    }

    /// HostRadio with a parameterless `onSelect` must NOT pass the
    /// value payload (which is the natural Qt fallback).
    #[test]
    fn host_radio_on_select_parameterless_emits_no_args() {
        let m = component("X", vec![], vec![emit_decl("onSelect", vec![])]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostRadio".to_string(),
                part_name: None,
                props: vec![
                    LayoutProp {
                        name: "value".to_string(),
                        value: LayoutPropValue::String("vanilla".to_string()),
                    },
                    LayoutProp {
                        name: "onSelect".to_string(),
                        value: LayoutPropValue::EmitRef("onSelect".to_string()),
                    },
                ],
                children: Vec::new(),
            },
        };
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            r.output.contains("onCheckedChanged: if (checked) select()"),
            "missing parameterless onCheckedChanged dispatch in:\n{}",
            r.output
        );
    }

    /// HostNumberInput's `onChange` must respect arity too.
    #[test]
    fn host_number_input_on_change_parameterless_emits_no_args() {
        let m = component("X", vec![], vec![emit_decl("onChange", vec![])]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostNumberInput".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "onChange".to_string(),
                    value: LayoutPropValue::EmitRef("onChange".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(r.output.contains("onTextEdited: {"));
        assert!(r
            .output
            .contains("if (text.length > 0 && !isNaN(nextValue)) { change() }"));
        assert!(!r.output.contains("change(nextValue)"));
    }

    // -------- Test 21: HostInput with onCancel emits Keys.onEscapePressed --------

    /// `onCancel: emit: onAbort` lowers to a `Keys.onEscapePressed`
    /// block that calls the signal and marks the event accepted (the
    /// `event.accepted = true` line prevents QML's default Escape
    /// handling — e.g. closing a parent dialog — from also firing).
    #[test]
    fn host_input_on_cancel_emits_keys_escape_pressed() {
        let m = component("X", vec![], vec![emit_decl("onAbort", vec![])]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostInput".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "onCancel".to_string(),
                    value: LayoutPropValue::EmitRef("onAbort".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("Keys.onEscapePressed:"),
            "missing Keys.onEscapePressed in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("abort()"),
            "missing abort() call in:\n{}",
            result.output
        );
        assert!(
            result
                .output
                .contains("Keys.onEscapePressed: function(event) { abort(); event.accepted = true }"),
            "Escape must take `event` as a declared parameter:\n{}",
            result.output
        );
        assert_no_injected_key_parameters(&result.output);
    }

    /// Qt 6 deprecates injecting a signal's parameters into a handler block
    /// (`Keys.onEscapePressed: { ...; event.accepted = true }`): it warns
    /// "Parameter \"event\" is not declared" at run time and is slated for
    /// removal. Every `Keys.*` handler that touches `event` must declare it,
    /// as `function(event) { ... }`.
    fn assert_no_injected_key_parameters(qml: &str) {
        for line in qml.lines() {
            let line = line.trim_start();
            if line.starts_with("Keys.on") && line.contains("event.") {
                assert!(
                    line.contains(": function(event) {"),
                    "a Keys handler uses an injected `event`: {line}\nin:\n{qml}"
                );
            }
        }
    }

    // -------- Test 22: HostButton with label + onTap --------

    /// `HostButton` lowers to `Button { text: ...; onClicked: ... }`
    /// from `QtQuick.Controls`. The `label` prop maps to QML's
    /// `text` (the canonical Button label property in Controls 2.x);
    /// `onTap` maps to `onClicked`.
    #[test]
    fn host_button_with_label_and_on_tap_emits_button_block() {
        let m = component("X", vec![], vec![emit_decl("onSave", vec![])]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostButton".to_string(),
                part_name: None,
                props: vec![
                    LayoutProp {
                        name: "label".to_string(),
                        value: LayoutPropValue::String("Save".to_string()),
                    },
                    LayoutProp {
                        name: "onTap".to_string(),
                        value: LayoutPropValue::EmitRef("onSave".to_string()),
                    },
                ],
                children: Vec::new(),
            },
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("Button {"),
            "missing Button in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("text: \"Save\""),
            "missing label text in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("onClicked: save()"),
            "missing onClicked in:\n{}",
            result.output
        );
    }

    /// UI86: `selected:` reaches the Accessible attached object, never the
    /// Button's own `checkable`.
    #[test]
    fn host_button_selected_lowers_to_accessible_checked() {
        let m = component("X", vec![], vec![]);
        let button = |props: Vec<LayoutProp>| LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostButton".to_string(),
                part_name: None,
                props,
                children: Vec::new(),
            },
        };
        let selected = |value: LayoutPropValue| LayoutProp {
            name: "selected".to_string(),
            value,
        };
        for (value, expected) in [
            (
                LayoutPropValue::Keyword("false".into()),
                "property bool mosaicSelected: false",
            ),
            (
                LayoutPropValue::SlotRef("is-current".into()),
                "property bool mosaicSelected: Boolean(isCurrent)",
            ),
            (
                LayoutPropValue::Keyword("flag".into()),
                "property bool mosaicSelected: Boolean(flag)",
            ),
            (
                LayoutPropValue::Expr("( i == selectedIndex )".into()),
                "property bool mosaicSelected: Boolean(( i == selectedIndex ))",
            ),
        ] {
            let l = button(vec![selected(value)]);
            assert!(host_button_selected_is_native(&l.root));
            let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
            assert!(out.contains(expected), "expected {expected} in:\n{out}");
            // Controls overwrites the attached values when accessibility
            // activates; they are pushed back from `mosaicSelected`.
            for line in [
                "Accessible.checkable: true",
                "Accessible.checked: mosaicSelected",
                "onMosaicSelectedChanged: Accessible.checked = mosaicSelected",
                "Accessible.onCheckableChanged: if (!Accessible.checkable) Accessible.checkable = true",
                "Accessible.onCheckedChanged: if (Accessible.checked !== mosaicSelected) Accessible.checked = mosaicSelected",
            ] {
                assert!(out.contains(line), "missing {line} in:\n{out}");
            }
            assert!(!out.contains("\n        checkable:"), "the Button itself must not toggle:\n{out}");
        }
        let plain = button(vec![]);
        assert!(!host_button_selected_is_native(&plain.root));
        let out = from_pipeline(&m, &plain, &empty_style("X")).unwrap().output;
        assert!(!out.contains("Accessible.check"), "{out}");
        assert!(!out.contains("mosaicSelected"), "{out}");
        let string = button(vec![selected(LayoutPropValue::String("true".into()))]);
        assert!(!host_button_selected_is_native(&string.root));
        let unsafe_name = button(vec![selected(LayoutPropValue::Keyword("x; y".into()))]);
        assert!(matches!(
            from_pipeline(&m, &unsafe_name, &empty_style("X")),
            Err(PipelineEmitError::UnsafeSlotName(_))
        ));
    }

    #[test]
    fn host_button_with_label_and_on_click_emits_button_block() {
        let m = component("X", vec![], vec![emit_decl("onSave", vec![])]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostButton".to_string(),
                part_name: None,
                props: vec![
                    LayoutProp {
                        name: "label".to_string(),
                        value: LayoutPropValue::String("Save".to_string()),
                    },
                    LayoutProp {
                        name: "onClick".to_string(),
                        value: LayoutPropValue::EmitRef("onSave".to_string()),
                    },
                ],
                children: Vec::new(),
            },
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("Button {"),
            "missing Button in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("text: \"Save\""),
            "missing label text in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("onClicked: save()"),
            "missing onClicked in:\n{}",
            result.output
        );
    }

    #[test]
    fn host_button_with_part_style_emits_native_button_style() {
        let style = StyleDef {
            component_name: "X".to_string(),
            parts: vec![mosstyle_compiler::PartStyle {
                name: "danger".to_string(),
                base: vec![
                    StyleProp {
                        name: "background".to_string(),
                        value: "#f87171".to_string(),
                    },
                    StyleProp {
                        name: "color".to_string(),
                        value: "#ffffff".to_string(),
                    },
                    StyleProp {
                        name: "padding".to_string(),
                        value: "10px".to_string(),
                    },
                    StyleProp {
                        name: "border-color".to_string(),
                        value: "#7f1d1d".to_string(),
                    },
                    StyleProp {
                        name: "border-width".to_string(),
                        value: "2px".to_string(),
                    },
                    StyleProp {
                        name: "border-radius".to_string(),
                        value: "7px".to_string(),
                    },
                ],
                transitions: vec![],
                states: vec![],
            }],
        };
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostButton".to_string(),
                part_name: Some("danger".to_string()),
                props: vec![LayoutProp {
                    name: "label".to_string(),
                    value: LayoutPropValue::String("Again".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let result = from_pipeline(&m, &l, &style).unwrap();
        assert!(
            result.output.contains("objectName: \"danger\""),
            "missing part-backed object name in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("palette.buttonText: \"#ffffff\""),
            "missing foreground style in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("background: Rectangle {"),
            "missing styled background in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("color: \"#f87171\""),
            "missing background color in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("radius: 7"),
            "missing radius in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("border.color: \"#7f1d1d\""),
            "missing border color in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("border.width: 2"),
            "missing border width in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("leftPadding: 10"),
            "missing padding in:\n{}",
            result.output
        );
    }

    // -------- Test 23: HostButton with disabled flips to enabled --------

    /// `disabled: slot: x` lowers to `enabled: !x` — the polarity flip
    /// happens at lowering time because QML uses `enabled` (positive)
    /// rather than `disabled`. Verifies both a slot-ref and a literal
    /// `true` flow correctly.
    #[test]
    fn host_button_disabled_lowers_to_enabled_negated() {
        let m = component("X", vec![slot("is-saving", SlotType::Bool, false)], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostButton".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "disabled".to_string(),
                    value: LayoutPropValue::SlotRef("is-saving".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("enabled: !isSaving"),
            "missing 'enabled: !isSaving' in:\n{}",
            result.output
        );
    }

    /// UI61 — the axis reaches the QML. Both directions of the pair,
    /// and the cross-axis content pin asserted alongside the scrollbar
    /// policy: hiding a `ScrollBar` does NOT stop the content flicking
    /// on that axis, so the policy line alone would be a viewport that
    /// still scrolls sideways with no bar to show for it.
    #[test]
    fn ui61_each_axis_pins_the_cross_axis_and_hides_its_bar() {
        let scroll = |axis: Option<&str>| {
            let m = component("X", vec![], vec![]);
            let l = LayoutDef {
                component_name: "X".to_string(),
                root: LayoutNode {
                    tag: "HostScroll".to_string(),
                    part_name: None,
                    props: axis
                        .map(|a| {
                            vec![LayoutProp {
                                name: "axis".to_string(),
                                value: LayoutPropValue::Keyword(a.to_string()),
                            }]
                        })
                        .unwrap_or_default(),
                    children: Vec::new(),
                },
            };
            from_pipeline(&m, &l, &empty_style("X")).unwrap().output
        };

        // Default and explicit `vertical` are the same viewport.
        for axis in [None, Some("vertical")] {
            let out = scroll(axis);
            assert!(
                out.contains("contentWidth: availableWidth"),
                "vertical must pin the horizontal extent, got:\n{out}"
            );
            assert!(
                out.contains("ScrollBar.horizontal.policy: ScrollBar.AlwaysOff"),
                "vertical must hide the horizontal bar, got:\n{out}"
            );
            assert!(
                !out.contains("ScrollBar.vertical.policy"),
                "vertical must not disable itself, got:\n{out}"
            );
        }

        let out = scroll(Some("horizontal"));
        assert!(
            out.contains("contentHeight: availableHeight")
                && out.contains("ScrollBar.vertical.policy: ScrollBar.AlwaysOff"),
            "horizontal must pin and hide the vertical axis, got:\n{out}"
        );
        assert!(
            !out.contains("ScrollBar.horizontal.policy"),
            "horizontal must not disable itself, got:\n{out}"
        );

        let out = scroll(Some("both"));
        assert!(
            !out.contains("AlwaysOff") && !out.contains("contentWidth: availableWidth"),
            "`both` must not disable either axis, got:\n{out}"
        );
    }

    // -------- Test 24: HostScroll emits ScrollView --------

    /// `HostScroll` wraps its children in a `ScrollView { ... }`. The
    /// children continue to lower normally inside the wrapper; the
    /// only structural change is the outer element.
    #[test]
    fn host_scroll_emits_scroll_view_wrapper() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostScroll".to_string(),
                part_name: None,
                props: Vec::new(),
                children: vec![LayoutNode {
                    tag: "Column".to_string(),
                    part_name: None,
                    props: Vec::new(),
                    children: vec![LayoutNode {
                        tag: "Text".to_string(),
                        part_name: None,
                        props: vec![LayoutProp {
                            name: "content".to_string(),
                            value: LayoutPropValue::String("Row 1".to_string()),
                        }],
                        children: Vec::new(),
                    }],
                }],
            },
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("ScrollView {"),
            "missing ScrollView wrapper in:\n{}",
            result.output
        );
        // Children still lower normally.
        assert!(
            result.output.contains("ColumnLayout {"),
            "child ColumnLayout missing in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("text: \"Row 1\""),
            "nested Text missing in:\n{}",
            result.output
        );
    }

    // -------- Test 25: QtQuick.Controls import added when needed --------

    /// The `QtQuick.Controls` import is added conditionally:
    /// only when the layout tree references a primitive that lowers
    /// to a Controls element. `HostButton` triggers it; a tree
    /// without any Host*-Controls primitive should NOT emit the
    /// import (keeping the dependency surface minimal).
    #[test]
    fn controls_import_added_only_when_button_used() {
        // With HostButton: import expected.
        let m = component("X", vec![], vec![emit_decl("onPress", vec![])]);
        let l_with = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostButton".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "label".to_string(),
                    value: LayoutPropValue::String("Go".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let r_with = from_pipeline(&m, &l_with, &empty_style("X")).unwrap();
        assert!(
            r_with.output.contains("import QtQuick.Controls"),
            "Controls import missing when HostButton present in:\n{}",
            r_with.output
        );

        // HostInput with a placeholder lowers to TextField, so it also
        // needs QtQuick.Controls.
        let l_placeholder = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostInput".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "placeholder".to_string(),
                    value: LayoutPropValue::String("Search".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let r_placeholder = from_pipeline(&m, &l_placeholder, &empty_style("X")).unwrap();
        assert!(
            r_placeholder.output.contains("import QtQuick.Controls"),
            "Controls import missing when HostInput uses placeholder/TextField:\n{}",
            r_placeholder.output
        );

        // Without any Host*-Controls primitive: NO Controls import.
        let m2 = component("Y", vec![], vec![]);
        let r_without = from_pipeline(&m2, &single_box_layout("Y"), &empty_style("Y")).unwrap();
        assert!(
            !r_without.output.contains("import QtQuick.Controls"),
            "Controls import must NOT appear when no Host*-Controls primitive used:\n{}",
            r_without.output
        );
    }

    // -------- HostTable tests (U29-K-qt §HostTable) --------

    /// Build a `HostTable` layout with the given children. Used as the
    /// test fixture for the HostTable suite.
    fn host_table(children: Vec<LayoutNode>) -> LayoutDef {
        LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostTable".to_string(),
                part_name: None,
                props: Vec::new(),
                children,
            },
        }
    }

    /// Build a `Text` cell with a literal string content. Saves typing.
    fn text_cell(s: &str) -> LayoutNode {
        LayoutNode {
            tag: "Text".to_string(),
            part_name: None,
            props: vec![LayoutProp {
                name: "content".to_string(),
                value: LayoutPropValue::String(s.to_string()),
            }],
            children: Vec::new(),
        }
    }

    /// Build a `Row` of `Text` cells. The HostTable sub-tag grammar
    /// expects rows inside sections.
    fn row_of(cells: Vec<&str>) -> LayoutNode {
        LayoutNode {
            tag: "Row".to_string(),
            part_name: None,
            props: Vec::new(),
            children: cells.into_iter().map(text_cell).collect(),
        }
    }

    /// Build a section sub-tag (HostTableHead/Body/Foot) wrapping rows.
    fn section(tag: &str, rows: Vec<LayoutNode>) -> LayoutNode {
        LayoutNode {
            tag: tag.to_string(),
            part_name: None,
            props: Vec::new(),
            children: rows,
        }
    }

    fn canonical_native_table_layout() -> LayoutDef {
        let for_node =
            |each: LayoutPropValue, as_name: &str, index: &str, child: LayoutNode| LayoutNode {
                tag: "For".to_string(),
                part_name: None,
                props: vec![
                    LayoutProp {
                        name: "each".to_string(),
                        value: each,
                    },
                    LayoutProp {
                        name: "as".to_string(),
                        value: LayoutPropValue::Keyword(as_name.to_string()),
                    },
                    LayoutProp {
                        name: "index".to_string(),
                        value: LayoutPropValue::Keyword(index.to_string()),
                    },
                ],
                children: vec![child],
            };
        let header_cell = LayoutNode {
            tag: "Box".to_string(),
            part_name: None,
            props: Vec::new(),
            children: vec![LayoutNode {
                tag: "Text".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "content".to_string(),
                    value: LayoutPropValue::Expr("h".to_string()),
                }],
                children: Vec::new(),
            }],
        };
        let body_cell = LayoutNode {
            tag: "Box".to_string(),
            part_name: None,
            props: vec![
                LayoutProp {
                    name: "onClick".to_string(),
                    value: LayoutPropValue::EmitRef("onNavigate".to_string()),
                },
                LayoutProp {
                    name: "row".to_string(),
                    value: LayoutPropValue::Expr("r".to_string()),
                },
                LayoutProp {
                    name: "col".to_string(),
                    value: LayoutPropValue::Expr("c".to_string()),
                },
            ],
            children: vec![LayoutNode {
                tag: "Text".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "content".to_string(),
                    value: LayoutPropValue::Expr("v".to_string()),
                }],
                children: Vec::new(),
            }],
        };
        let header_for = for_node(
            LayoutPropValue::SlotRef("headers".to_string()),
            "h",
            "ch",
            header_cell,
        );
        let body_cells = for_node(
            LayoutPropValue::Keyword("row".to_string()),
            "v",
            "c",
            body_cell,
        );
        let body_rows = for_node(
            LayoutPropValue::SlotRef("rows".to_string()),
            "row",
            "r",
            LayoutNode {
                tag: "Row".to_string(),
                part_name: None,
                props: Vec::new(),
                children: vec![body_cells],
            },
        );
        host_table(vec![
            section(
                "HostTableHead",
                vec![LayoutNode {
                    tag: "Row".to_string(),
                    part_name: None,
                    props: Vec::new(),
                    children: vec![header_for],
                }],
            ),
            section("HostTableBody", vec![body_rows]),
        ])
    }

    /// Count substring occurrences (helper for "exactly N divider Rectangles"
    /// style assertions).
    fn count_occurrences(s: &str, needle: &str) -> usize {
        s.matches(needle).count()
    }

    // -------- Test 27: empty HostTable emits ColumnLayout skeleton --------

    /// An empty `HostTable` (no sections) lowers to a bare
    /// `ColumnLayout { spacing: 0 }`. No rows, no divider — but the
    /// container is present so downstream styling can still target it.
    #[test]
    fn empty_host_table_emits_column_layout_skeleton() {
        let m = component("X", vec![], vec![]);
        let l = host_table(vec![]);
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("ColumnLayout {"),
            "missing ColumnLayout in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("spacing: 0"),
            "missing spacing: 0 in:\n{}",
            result.output
        );
        assert!(
            !result.output.contains("RowLayout {"),
            "unexpected RowLayout in empty HostTable:\n{}",
            result.output
        );
        // No divider Rectangle for an empty table.
        assert!(
            !result.output.contains("height: 1"),
            "unexpected divider in empty HostTable:\n{}",
            result.output
        );
    }

    #[test]
    fn canonical_host_table_emits_native_model_semantics_and_activation() {
        let m = component(
            "X",
            vec![
                slot(
                    "headers",
                    SlotType::List(Box::new(ListInnerType::Text)),
                    true,
                ),
                slot(
                    "rows",
                    SlotType::List(Box::new(ListInnerType::List(Box::new(ListInnerType::Text)))),
                    true,
                ),
            ],
            vec![emit_decl(
                "onNavigate",
                vec![
                    param("row", EmitPayloadType::Number),
                    param("col", EmitPayloadType::Number),
                ],
            )],
        );
        let layout = canonical_native_table_layout();
        assert!(host_table_has_native_semantics(&layout.root));

        let result = from_pipeline_with_options(
            &m,
            &layout,
            &empty_style("X"),
            &EmitOptions {
                emit_project: true,
                ..EmitOptions::default()
            },
        )
        .unwrap();
        assert!(result.output.contains("import QtQuick.Controls"));
        assert!(result.output.contains("HorizontalHeaderView {"));
        assert!(result.output.contains("TableView {"));
        assert!(result.output.contains("Accessible.role: Accessible.Table"));
        assert!(result.output.contains("Accessible.role: Accessible.Cell"));
        assert!(result.output.contains("Keys.onReturnPressed: function(event) {"));
        assert!(result.output.contains("Keys.onEnterPressed: function(event) {"));
        assert!(result.output.contains("Keys.onSpacePressed: function(event) {"));
        assert_no_injected_key_parameters(&result.output);
        assert!(result.output.contains("TapHandler {"));
        assert!(result.output.contains("navigate((r), (c))"));
        assert!(result
            .output
            .contains("active: mosaicTable0.nativeModel === null"));

        let project = result.project.expect("project files");
        assert!(project.main_cpp.contains("class MosaicTableModel final"));
        assert!(project.main_cpp.contains("QAbstractTableModel"));
        assert!(project.main_cpp.contains("headerData("));
        assert!(project
            .main_cpp
            .contains("mosaicNativeTableModels.reserve(1)"));
        assert!(project.main_cpp.contains("#include \"main.moc\""));
    }

    #[test]
    fn native_host_table_shape_rejects_unsupported_foot_and_inner_collection() {
        let mut with_foot = canonical_native_table_layout();
        with_foot
            .root
            .children
            .push(section("HostTableFoot", Vec::new()));
        assert!(!host_table_has_native_semantics(&with_foot.root));

        let mut wrong_inner_collection = canonical_native_table_layout();
        let inner_for =
            &mut wrong_inner_collection.root.children[1].children[0].children[0].children[0];
        inner_for
            .props
            .iter_mut()
            .find(|prop| prop.name == "each")
            .unwrap()
            .value = LayoutPropValue::SlotRef("headers".to_string());
        assert!(!host_table_has_native_semantics(
            &wrong_inner_collection.root
        ));

        let m = component("X", vec![], vec![]);
        let result = from_pipeline_with_options(
            &m,
            &host_table(Vec::new()),
            &empty_style("X"),
            &EmitOptions {
                emit_project: true,
                ..EmitOptions::default()
            },
        )
        .unwrap();
        assert!(!result.output.contains("mosaicNativeTableModels"));
        assert!(!result
            .project
            .unwrap()
            .main_cpp
            .contains("QAbstractTableModel"));
    }

    // -------- Test 28: HostTableHead emits bold RowLayout cells --------

    /// `HostTableHead` rows lower to `RowLayout`s whose `Text` children
    /// each carry `font.bold: true`. Verifies both presence of the
    /// `RowLayout` and the bold attribute on the text cells.
    #[test]
    fn host_table_head_emits_bold_row_layout() {
        let m = component("X", vec![], vec![]);
        let l = host_table(vec![section("HostTableHead", vec![row_of(vec!["A", "B"])])]);
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("RowLayout {"),
            "missing RowLayout in head:\n{}",
            result.output
        );
        assert!(
            result.output.contains("text: \"A\""),
            "missing first header cell text:\n{}",
            result.output
        );
        assert!(
            result.output.contains("text: \"B\""),
            "missing second header cell text:\n{}",
            result.output
        );
        // Both header cells must be bold — expect exactly 2 occurrences.
        assert_eq!(
            count_occurrences(&result.output, "font.bold: true"),
            2,
            "expected 2 font.bold lines in:\n{}",
            result.output
        );
    }

    // -------- Test 29: HostTableBody emits plain RowLayouts --------

    /// `HostTableBody` rows lower to `RowLayout { Text {...} ... }`
    /// without the bold flag. With no head, no divider should appear.
    #[test]
    fn host_table_body_emits_plain_row_layout() {
        let m = component("X", vec![], vec![]);
        let l = host_table(vec![section(
            "HostTableBody",
            vec![row_of(vec!["1", "2"]), row_of(vec!["3", "4"])],
        )]);
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        // Two body rows → two RowLayouts.
        assert_eq!(
            count_occurrences(&result.output, "RowLayout {"),
            2,
            "expected 2 RowLayouts in:\n{}",
            result.output
        );
        // No bolding outside head sections.
        assert!(
            !result.output.contains("font.bold: true"),
            "unexpected bold cell in body-only table:\n{}",
            result.output
        );
        // No divider Rectangle without a head/foot section.
        assert!(
            !result.output.contains("height: 1"),
            "unexpected divider with body-only table:\n{}",
            result.output
        );
    }

    // -------- Test 30: HostTableFoot is preceded by a divider --------

    /// `HostTableFoot` lowers to a `RowLayout` *preceded by* a 1px
    /// `Rectangle` divider. Verifies the divider appears literally
    /// before the foot's RowLayout in the output.
    #[test]
    fn host_table_foot_is_preceded_by_divider() {
        let m = component("X", vec![], vec![]);
        let l = host_table(vec![section(
            "HostTableFoot",
            vec![row_of(vec!["total", "100"])],
        )]);
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        // Find positions of divider and the foot's RowLayout. Divider
        // (height: 1 line) must come before the RowLayout opening.
        let divider_pos = result.output.find("height: 1").expect("divider not found");
        let row_pos = result
            .output
            .find("RowLayout {")
            .expect("foot RowLayout not found");
        assert!(
            divider_pos < row_pos,
            "divider must precede foot's RowLayout in:\n{}",
            result.output
        );
    }

    // -------- Test 31: Head + Body emit head, divider, then body --------

    /// With both a head and a body, the output order is:
    ///   head's RowLayout → divider Rectangle → body's RowLayout.
    /// Asserts the three structural positions in the output.
    #[test]
    fn host_table_head_then_body_emits_in_order() {
        let m = component("X", vec![], vec![]);
        let l = host_table(vec![
            section("HostTableHead", vec![row_of(vec!["A", "B"])]),
            section("HostTableBody", vec![row_of(vec!["1", "2"])]),
        ]);
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        let head_pos = result
            .output
            .find("text: \"A\"")
            .expect("head cell not found");
        let divider_pos = result.output.find("height: 1").expect("divider not found");
        let body_pos = result
            .output
            .find("text: \"1\"")
            .expect("body cell not found");
        assert!(
            head_pos < divider_pos && divider_pos < body_pos,
            "expected head < divider < body in:\n{}",
            result.output
        );
        // Exactly one divider between head and body.
        assert_eq!(
            count_occurrences(&result.output, "height: 1"),
            1,
            "expected exactly 1 divider in:\n{}",
            result.output
        );
    }

    // -------- Test 32: HostTableColGroup is ignored with a comment --------

    /// `HostTableColGroup` has no QML analog. It must not break
    /// emission; instead a self-documenting comment is emitted.
    #[test]
    fn host_table_col_group_emits_comment_and_does_not_break() {
        let m = component("X", vec![], vec![]);
        let l = host_table(vec![
            LayoutNode {
                tag: "HostTableColGroup".to_string(),
                part_name: None,
                props: Vec::new(),
                children: Vec::new(),
            },
            section("HostTableBody", vec![row_of(vec!["1"])]),
        ]);
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("// HostTableColGroup"),
            "missing ColGroup comment in:\n{}",
            result.output
        );
        // The body still renders normally.
        assert!(
            result.output.contains("text: \"1\""),
            "body row missing after ColGroup in:\n{}",
            result.output
        );
    }

    // -------- Test 33: orphan HostTableHead outside HostTable --------

    /// A `HostTableHead` (or any sub-tag) used as a top-level root
    /// outside a `HostTable` parent emits a self-documenting QML
    /// comment rather than erroring. Defensive — the grammar should
    /// prevent this, but the emitter should not crash on malformed
    /// trees.
    #[test]
    fn orphan_host_table_head_emits_comment_no_error() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostTableHead".to_string(),
                part_name: None,
                props: Vec::new(),
                children: Vec::new(),
            },
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("// orphan HostTableHead"),
            "missing orphan comment in:\n{}",
            result.output
        );
        // Critically — no RowLayout or Rectangle escaping from an orphan.
        assert!(
            !result.output.contains("RowLayout {"),
            "orphan must not emit RowLayout in:\n{}",
            result.output
        );
    }

    // -------- Test 34: part_name on HostTable does not break --------

    /// Until styling integration lands for tables, a `part_name` on the
    /// `HostTable` itself is accepted silently — the emitter must not
    /// reject the node. Verifies the output still contains the
    /// `ColumnLayout` skeleton.
    #[test]
    fn host_table_part_name_does_not_break_emission() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostTable".to_string(),
                part_name: Some("data-grid".to_string()),
                props: Vec::new(),
                children: vec![section("HostTableBody", vec![row_of(vec!["x"])])],
            },
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("ColumnLayout {"),
            "missing ColumnLayout when part_name present:\n{}",
            result.output
        );
        assert!(
            result.output.contains("RowLayout {"),
            "missing body RowLayout when part_name present:\n{}",
            result.output
        );
    }

    // ================================================================
    // UI31 — HostTable a11y gate + RTL contract (Qt backend)
    //
    // Mirrors the React (#4143), HTML (#4156), WebComponent (#4162),
    // and Flutter (#4166) precedents:
    //
    // - **A11y gate**: the Qt lowering must continue to emit the
    //   semantic ColumnLayout-of-RowLayout shape (which screen
    //   readers + Qt's Accessibility framework see as a structured
    //   table), never collapse to a `Rectangle` of `Text` mess.
    // - **RTL gate**: when `dir:` is authored, the ColumnLayout
    //   carries `LayoutMirroring.enabled: ...` so column ordering
    //   flips for RTL locales. Allow-list is `ltr|rtl|auto`; unknown
    //   keywords drop silently.
    // ================================================================

    /// Helper: build a `HostTable` LayoutDef carrying a `dir:` prop.
    fn host_table_with_dir(value: LayoutPropValue) -> LayoutDef {
        LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostTable".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "dir".to_string(),
                    value,
                }],
                children: vec![section("HostTableBody", vec![row_of(vec!["x"])])],
            },
        }
    }

    /// UI31 §3.1 a11y gate — `HostTable` MUST continue to lower to
    /// the structural `ColumnLayout` + `RowLayout` shape that
    /// preserves the semantic table structure for Qt's accessibility
    /// framework. A regression to a flat `Rectangle` mess would
    /// break screen-reader navigation.
    #[test]
    fn ui31_a11y_host_table_uses_structural_columnlayout_of_rowlayouts() {
        let m = component("X", vec![], vec![]);
        let l = host_table(vec![section("HostTableBody", vec![row_of(vec!["a"])])]);
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            r.output.contains("ColumnLayout {"),
            "HostTable must lower to ColumnLayout, got:\n{}",
            r.output
        );
        assert!(
            r.output.contains("RowLayout {"),
            "HostTable body must include RowLayout rows, got:\n{}",
            r.output
        );
    }

    /// UI31 §3.2 RTL contract — `dir: rtl` keyword emits
    /// `LayoutMirroring.enabled: true` plus `childrenInherit: true`
    /// so the flip propagates into the body's `RowLayout` rows.
    #[test]
    fn ui31_rtl_host_table_dir_rtl_keyword_enables_layout_mirroring() {
        let m = component("X", vec![], vec![]);
        let l = host_table_with_dir(LayoutPropValue::Keyword("rtl".to_string()));
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            r.output.contains("LayoutMirroring.enabled: true"),
            "expected LayoutMirroring.enabled: true, got:\n{}",
            r.output
        );
        assert!(
            r.output.contains("LayoutMirroring.childrenInherit: true"),
            "expected LayoutMirroring.childrenInherit: true, got:\n{}",
            r.output
        );
    }

    /// `dir: ltr` keyword emits the explicit-disable form. Symmetry
    /// with the `rtl` test; the explicit `false` is the right thing
    /// for an author who wants to *override* an ambient RTL
    /// ancestor — without this, `LayoutMirroring` would still
    /// inherit from a parent that set it.
    #[test]
    fn ui31_rtl_host_table_dir_ltr_keyword_explicitly_disables_mirroring() {
        let m = component("X", vec![], vec![]);
        let l = host_table_with_dir(LayoutPropValue::Keyword("ltr".to_string()));
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            r.output.contains("LayoutMirroring.enabled: false"),
            "expected LayoutMirroring.enabled: false, got:\n{}",
            r.output
        );
    }

    /// `dir: auto` keyword is the spec-mandated "let the host
    /// decide". QML has no auto enum; the right behaviour is to NOT
    /// emit the attached property so any ancestor's `LayoutMirroring`
    /// flows through unchanged.
    #[test]
    fn ui31_rtl_host_table_dir_auto_keyword_does_not_emit_attached_property() {
        let m = component("X", vec![], vec![]);
        let l = host_table_with_dir(LayoutPropValue::Keyword("auto".to_string()));
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            !r.output.contains("LayoutMirroring"),
            "auto must NOT emit LayoutMirroring, got:\n{}",
            r.output
        );
        assert!(
            r.output.contains("ColumnLayout {"),
            "bare ColumnLayout should still render, got:\n{}",
            r.output
        );
    }

    /// `dir: slot: layout-direction` interpolates the bound slot
    /// (camel-cased to `layoutDirection`) into the
    /// `LayoutMirroring.enabled:` binding. The slot is expected to
    /// evaluate to a `bool`. Slot name goes through
    /// `is_safe_identifier` so it can't smuggle malicious QML.
    #[test]
    fn ui31_rtl_host_table_dir_slot_ref_interpolates_camel_case_identifier() {
        let m = component(
            "X",
            vec![slot("layout-direction", SlotType::Bool, true)],
            vec![],
        );
        let l = host_table_with_dir(LayoutPropValue::SlotRef("layout-direction".to_string()));
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            r.output
                .contains("LayoutMirroring.enabled: layoutDirection"),
            "expected LayoutMirroring.enabled: layoutDirection, got:\n{}",
            r.output
        );
    }

    /// Unknown `dir:` keywords (anything outside the `ltr|rtl|auto`
    /// allow-list) MUST drop silently — this is the security gate
    /// against attribute-value breakout. An attacker-controlled
    /// keyword cannot inject QML because it never reaches the format
    /// string. Test payload includes a `; pwn()` to nail down the
    /// security claim.
    #[test]
    fn ui31_rtl_host_table_unknown_dir_keyword_drops_silently() {
        let m = component("X", vec![], vec![]);
        let l = host_table_with_dir(LayoutPropValue::Keyword(
            "true; Component.onCompleted: pwn()".to_string(),
        ));
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            !r.output.contains("pwn()"),
            "unknown keyword payload must not appear, got:\n{}",
            r.output
        );
        assert!(
            !r.output.contains("LayoutMirroring"),
            "unknown keyword must NOT emit LayoutMirroring, got:\n{}",
            r.output
        );
        assert!(
            r.output.contains("ColumnLayout {"),
            "bare ColumnLayout should still render, got:\n{}",
            r.output
        );
    }

    /// Regression guard — `HostTable` with no `dir:` prop emits no
    /// `LayoutMirroring` line. A future refactor that always-emits
    /// would break authors who rely on ambient inheritance.
    #[test]
    fn ui31_rtl_host_table_without_dir_prop_emits_no_layout_mirroring() {
        let m = component("X", vec![], vec![]);
        let l = host_table(vec![section("HostTableBody", vec![row_of(vec!["x"])])]);
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            !r.output.contains("LayoutMirroring"),
            "no LayoutMirroring expected when dir absent, got:\n{}",
            r.output
        );
    }

    // -------- Test 26: unknown primitives still produce UnknownPrimitive --------

    /// `If`, `For`, `Else`, and `HostTable` are all now lowered by
    /// dedicated emitters. Verify that the `UnknownPrimitive` error path
    /// still fires for *genuinely* unknown tags so we don't silently
    /// accept malformed input. (`HostTable`/`For`/`If` lowerings have
    /// their own dedicated tests below.)
    #[test]
    fn unknown_primitive_still_errors() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "FlibbertyJibbet".to_string(),
                part_name: None,
                props: Vec::new(),
                children: Vec::new(),
            },
        };
        let err =
            from_pipeline(&m, &l, &empty_style("X")).expect_err("unknown primitive must error");
        assert!(
            matches!(err, PipelineEmitError::UnknownPrimitive(ref t) if t == "FlibbertyJibbet"),
            "expected UnknownPrimitive(FlibbertyJibbet), got {err:?}"
        );
    }
    // =====================================================================
    // U29-K-qt — `For` / `If` / `Else` meta-primitive tests
    // =====================================================================
    //
    // The For/If/Else lowering is described in `emit_for_qml` and
    // `emit_if_qml`. The tests below pin every documented case.

    // ---- Test fixtures for For/If --------

    /// Build a `For` node with `each: slot: <each_slot>`, `as: <as_name>`,
    /// optional `index: <index_name>`, wrapping the given body.
    fn for_with_slot_each(
        each_slot: &str,
        as_name: &str,
        index_name: Option<&str>,
        body: Vec<LayoutNode>,
    ) -> LayoutNode {
        let mut props = vec![
            LayoutProp {
                name: "each".to_string(),
                value: LayoutPropValue::SlotRef(each_slot.to_string()),
            },
            LayoutProp {
                name: "as".to_string(),
                value: LayoutPropValue::Keyword(as_name.to_string()),
            },
        ];
        if let Some(idx) = index_name {
            props.push(LayoutProp {
                name: "index".to_string(),
                value: LayoutPropValue::Keyword(idx.to_string()),
            });
        }
        LayoutNode {
            tag: "For".to_string(),
            part_name: None,
            props,
            children: body,
        }
    }

    /// Build an `If` node with `when: slot: <slot>` wrapping the given body.
    fn if_with_slot_when(slot: &str, body: Vec<LayoutNode>) -> LayoutNode {
        LayoutNode {
            tag: "If".to_string(),
            part_name: None,
            props: vec![LayoutProp {
                name: "when".to_string(),
                value: LayoutPropValue::SlotRef(slot.to_string()),
            }],
            children: body,
        }
    }

    /// Build a bare `Else` node with the given body.
    fn else_node(body: Vec<LayoutNode>) -> LayoutNode {
        LayoutNode {
            tag: "Else".to_string(),
            part_name: None,
            props: Vec::new(),
            children: body,
        }
    }

    // -------- Test 35: For (each: slot) emits Repeater + camelCased model --------

    /// `For (each: slot: viewport-rows, as: row)` lowers to
    /// `Repeater { model: viewportRows; delegate: Item { property var row: modelData; ... } }`.
    /// Verifies the model name is camelCased and the delegate exposes
    /// the `as:` binding as a property.
    #[test]
    fn for_with_slot_each_emits_repeater_with_camel_model() {
        let m = component("X", vec![], vec![]);
        let row = LayoutNode {
            tag: "Row".to_string(),
            part_name: None,
            props: Vec::new(),
            children: vec![for_with_slot_each("viewport-rows", "row", None, vec![])],
        };
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: row,
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("Repeater {"),
            "missing Repeater in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("model: viewportRows"),
            "missing camelCased model in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("delegate: Item {"),
            "missing delegate Item in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("required property var modelData"),
            "Bound delegate must declare Repeater modelData explicitly:\n{}",
            result.output
        );
        assert!(
            result.output.contains("property var row: modelData"),
            "missing as-binding property in:\n{}",
            result.output
        );
    }

    // -------- Test 36: For with index: binds both name properties --------

    /// `For (each: slot: rows, as: row, index: r)` produces *both*
    /// delegate properties: `property var row: modelData` and
    /// `property int r: index`. When `index:` is omitted, only the
    /// `as:` property appears.
    #[test]
    fn for_with_index_binds_both_as_and_index_properties() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: for_with_slot_each("rows", "row", Some("r"), vec![]),
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("property var row: modelData"),
            "missing as-binding in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("property int r: index"),
            "missing index-binding in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("required property int index"),
            "Bound delegate must declare Repeater index explicitly:\n{}",
            result.output
        );

        // Negative: dropping index: → only one property line.
        let l2 = LayoutDef {
            component_name: "X".to_string(),
            root: for_with_slot_each("rows", "row", None, vec![]),
        };
        let r2 = from_pipeline(&m, &l2, &empty_style("X")).unwrap();
        assert!(
            !r2.output.contains("property int"),
            "index property should be absent when index: is unbound; got:\n{}",
            r2.output
        );
    }

    // -------- Test 37: For with Expr each emits expression verbatim --------

    /// `For (each: <expr>, as: col)` passes the expression text through
    /// verbatim into `model:`. The `Expr` variant of `LayoutPropValue`
    /// carries the reconstructed source substring (UI29 §3.3); QML's
    /// expression grammar overlaps with JavaScript so member access /
    /// comparisons / boolean ops just pass through.
    #[test]
    fn for_with_expr_each_emits_expression_verbatim() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "For".to_string(),
                part_name: None,
                props: vec![
                    LayoutProp {
                        name: "each".to_string(),
                        value: LayoutPropValue::Expr("cols.visible".to_string()),
                    },
                    LayoutProp {
                        name: "as".to_string(),
                        value: LayoutPropValue::Keyword("col".to_string()),
                    },
                ],
                children: Vec::new(),
            },
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("model: cols.visible"),
            "missing verbatim Expr in model:\n{}",
            result.output
        );
    }

    // -------- Test 38: For body uses the as-bound name as bare identifier --------

    /// A `Text { content: slot: row }` *inside* a `For (..., as: row)`
    /// body lowers to `text: row` — the delegate `property var row:
    /// modelData` puts the user-chosen name in QML's scope, so the bare
    /// identifier resolves to the per-iteration value. (We treat the
    /// inner reference as a slot ref because the moslayout grammar
    /// reuses the `slot:` prefix for both real slots and `For`-bound
    /// names — see UI29 §3.4.)
    #[test]
    fn for_body_references_as_bound_name() {
        let m = component("X", vec![], vec![]);
        let inner_text = LayoutNode {
            tag: "Text".to_string(),
            part_name: None,
            props: vec![LayoutProp {
                name: "content".to_string(),
                value: LayoutPropValue::SlotRef("row".to_string()),
            }],
            children: Vec::new(),
        };
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: for_with_slot_each("rows", "row", None, vec![inner_text]),
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("property var row: modelData"),
            "missing delegate property in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("text: row"),
            "missing bare-identifier text binding in:\n{}",
            result.output
        );
    }

    // -------- Test 39: If with then branch only emits one Loader --------

    /// A bare `If (when: slot: editing) { ... }` with no following
    /// `Else` sibling lowers to a *single* `Loader { active: editing;
    /// sourceComponent: Component { ... } }`. The negated-condition
    /// loader is omitted.
    #[test]
    fn if_with_then_only_emits_single_loader() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: if_with_slot_when(
                "editing",
                vec![LayoutNode {
                    tag: "Text".to_string(),
                    part_name: None,
                    props: vec![LayoutProp {
                        name: "content".to_string(),
                        value: LayoutPropValue::String("on".to_string()),
                    }],
                    children: Vec::new(),
                }],
            ),
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert_eq!(
            count_occurrences(&result.output, "Loader {"),
            1,
            "expected exactly 1 Loader for bare If in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("active: editing"),
            "missing active:editing binding in:\n{}",
            result.output
        );
        assert!(
            !result.output.contains("active: !editing"),
            "unexpected negated active without Else in:\n{}",
            result.output
        );
    }

    // -------- Test 40: If + Else emits two Loaders with inverted active --------

    /// When an `If` is followed by a paired `Else` sibling, the emitter
    /// produces two Loaders: one with `active: <cond>` and one with
    /// `active: !<cond>`. The sibling pairing is performed by
    /// `emit_qml_children` on the enclosing parent.
    #[test]
    fn if_plus_else_emits_two_loaders_with_inverted_active() {
        let m = component("X", vec![], vec![]);
        // Parent Row containing If, Else as adjacent siblings.
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "Row".to_string(),
                part_name: None,
                props: Vec::new(),
                children: vec![
                    if_with_slot_when(
                        "editing",
                        vec![LayoutNode {
                            tag: "Text".to_string(),
                            part_name: None,
                            props: vec![LayoutProp {
                                name: "content".to_string(),
                                value: LayoutPropValue::String("yes".to_string()),
                            }],
                            children: Vec::new(),
                        }],
                    ),
                    else_node(vec![LayoutNode {
                        tag: "Text".to_string(),
                        part_name: None,
                        props: vec![LayoutProp {
                            name: "content".to_string(),
                            value: LayoutPropValue::String("no".to_string()),
                        }],
                        children: Vec::new(),
                    }]),
                ],
            },
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert_eq!(
            count_occurrences(&result.output, "Loader {"),
            2,
            "expected 2 Loaders for paired If+Else in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("active: editing"),
            "missing then-branch active in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("active: !editing"),
            "missing else-branch negated active in:\n{}",
            result.output
        );
        // The two branch bodies should appear in source order.
        let yes_pos = result
            .output
            .find("text: \"yes\"")
            .expect("missing then body");
        let no_pos = result
            .output
            .find("text: \"no\"")
            .expect("missing else body");
        assert!(
            yes_pos < no_pos,
            "Else body must follow If body in:\n{}",
            result.output
        );
    }

    // -------- Test 41: If with Expr when: emits expression verbatim --------

    /// An `If (when: <expr>) { ... }` writes the expression text
    /// verbatim into `active:`. The negated `active:` for the Else
    /// branch wraps the whole expression in parens so operator
    /// precedence isn't disturbed.
    #[test]
    fn if_with_expr_when_emits_expression_verbatim() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "Row".to_string(),
                part_name: None,
                props: Vec::new(),
                children: vec![
                    LayoutNode {
                        tag: "If".to_string(),
                        part_name: None,
                        props: vec![LayoutProp {
                            name: "when".to_string(),
                            value: LayoutPropValue::Expr("r == editRow".to_string()),
                        }],
                        children: vec![],
                    },
                    else_node(vec![]),
                ],
            },
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("active: r == editRow"),
            "missing verbatim Expr active in:\n{}",
            result.output
        );
        // The else's `active:` must wrap the complex expression in parens
        // so the leading `!` binds correctly.
        assert!(
            result.output.contains("active: !(r == editRow)"),
            "missing parenthesised negated active in:\n{}",
            result.output
        );
    }

    // -------- Test 42: Orphan Else emits a QML comment --------

    /// A standalone `Else` at the root (no preceding `If` to pair
    /// with) emits a `// orphan Else (no preceding If)` comment
    /// rather than erroring. Same defensive shape as the orphan
    /// HostTable-sub-tag handling.
    #[test]
    fn orphan_else_emits_comment() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: else_node(vec![]),
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("// orphan Else (no preceding If)"),
            "missing orphan-Else comment in:\n{}",
            result.output
        );
        // Defensive: no Loader should be emitted for an orphan Else.
        assert!(
            !result.output.contains("Loader {"),
            "orphan Else must not emit Loader in:\n{}",
            result.output
        );
    }

    // -------- Test 43: Else not immediately following If is orphan --------

    /// `If { } Text { } Else { }` is **not** a paired chain — the
    /// pairing rule (UI29 §3.2) requires `Else` to *immediately* follow
    /// the `If`. The intervening `Text` breaks the pair, so the `Else`
    /// emits as an orphan comment and the `If` lowers as a single
    /// Loader.
    #[test]
    fn else_not_immediately_after_if_is_orphan() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "Row".to_string(),
                part_name: None,
                props: Vec::new(),
                children: vec![
                    if_with_slot_when("editing", vec![]),
                    LayoutNode {
                        tag: "Text".to_string(),
                        part_name: None,
                        props: vec![LayoutProp {
                            name: "content".to_string(),
                            value: LayoutPropValue::String("spacer".to_string()),
                        }],
                        children: Vec::new(),
                    },
                    else_node(vec![]),
                ],
            },
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert_eq!(
            count_occurrences(&result.output, "Loader {"),
            1,
            "expected exactly 1 Loader (the If only) in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("// orphan Else"),
            "missing orphan-Else comment in:\n{}",
            result.output
        );
    }

    // -------- Test 44: Nested For loops work --------

    /// A `For` inside a `For` body produces two nested `Repeater`s,
    /// each with its own `as:` binding on its delegate. The inner
    /// delegate property uses the inner `as:` name; the outer uses
    /// the outer `as:` name. This pins the shared
    /// `emit_qml_children` walk inside the delegate.
    #[test]
    fn nested_for_loops_work() {
        let m = component("X", vec![], vec![]);
        let inner = for_with_slot_each("columns", "col", Some("c"), vec![]);
        let outer = for_with_slot_each("rows", "row", Some("r"), vec![inner]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: outer,
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert_eq!(
            count_occurrences(&result.output, "Repeater {"),
            2,
            "expected 2 Repeaters for nested For in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("property var row: modelData"),
            "missing outer as-binding in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("property var col: modelData"),
            "missing inner as-binding in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("property int r: index"),
            "missing outer index-binding in:\n{}",
            result.output
        );
        assert!(
            result.output.contains("property int c: index"),
            "missing inner index-binding in:\n{}",
            result.output
        );
        // The outer Repeater must enclose the inner one (positionally).
        let outer_pos = result.output.find("model: rows").expect("outer model");
        let inner_pos = result.output.find("model: columns").expect("inner model");
        assert!(
            outer_pos < inner_pos,
            "outer Repeater must enclose inner in:\n{}",
            result.output
        );
    }

    // -------- Test 45: If branch body wrapped in a layout when multi-child --------

    /// QML's `Component { ... }` requires exactly one top-level child.
    /// A multi-child `If` body is wrapped in one layout so the `Component`
    /// stays well-formed and the body has an implicit size (UI21 §2.2,
    /// rule 7). At the component root there is no parent layout, so the
    /// body is CSS block flow: a `ColumnLayout` with no spacing. A
    /// single-child body is emitted inline without the wrapper to keep the
    /// output clean.
    #[test]
    fn if_multi_child_body_wraps_in_a_column_layout() {
        let m = component("X", vec![], vec![]);
        let text = |s: &str| LayoutNode {
            tag: "Text".to_string(),
            part_name: None,
            props: vec![LayoutProp {
                name: "content".to_string(),
                value: LayoutPropValue::String(s.to_string()),
            }],
            children: Vec::new(),
        };

        // Multi-child If body → wrapped in a ColumnLayout.
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: if_with_slot_when("show", vec![text("a"), text("b")]),
        };
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        // Both children's content must appear (literal text values).
        assert!(
            result.output.contains("text: \"a\""),
            "got:\n{}",
            result.output
        );
        assert!(
            result.output.contains("text: \"b\""),
            "got:\n{}",
            result.output
        );
        // The body is one layout holding both texts, not a bare `Item`
        // (which would publish 0 x 0 and pile them on its origin).
        assert!(
            result
                .output
                .contains("sourceComponent: Component {\n            ColumnLayout {\n                spacing: 0\n"),
            "expected a ColumnLayout wrapping the multi-child If body in:\n{}",
            result.output
        );
        assert_eq!(
            count_occurrences(&result.output, "Item {"),
            1,
            "only the component root may be an Item in:\n{}",
            result.output
        );
    }

    // =====================================================================
    // U29-1-K-qt — `HostDialog` kernel primitive tests
    // =====================================================================
    //
    // The HostDialog lowering is described in `emit_host_dialog_qml`. The
    // tests below pin every documented case.

    /// Build a bare `HostDialog` node with the given props and children.
    fn host_dialog(props: Vec<LayoutProp>, children: Vec<LayoutNode>) -> LayoutNode {
        LayoutNode {
            tag: "HostDialog".to_string(),
            part_name: None,
            props,
            children,
        }
    }

    /// Wrap a HostDialog as the root of a `LayoutDef` for component "X".
    fn dialog_layout(props: Vec<LayoutProp>, children: Vec<LayoutNode>) -> LayoutDef {
        LayoutDef {
            component_name: "X".to_string(),
            root: host_dialog(props, children),
        }
    }

    // -------- Test 46: empty HostDialog emits Popup skeleton --------

    /// An empty `HostDialog` (no props, no children) lowers to a
    /// `Popup { modal: true; visible: false; closePolicy: ...;
    /// contentItem: ColumnLayout { } }`. The contentItem is always
    /// emitted so the Popup has a well-defined body to anchor styling.
    #[test]
    fn empty_host_dialog_emits_popup_skeleton() {
        let m = component("X", vec![], vec![]);
        let l = dialog_layout(vec![], vec![]);
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("Popup {"),
            "missing Popup in:\n{}",
            result.output
        );
        // Default modal is true (UI29-1 §2.1).
        assert!(
            result.output.contains("modal: true"),
            "missing default modal:true in:\n{}",
            result.output
        );
        // No `open` prop → visible: false default.
        assert!(
            result.output.contains("visible: false"),
            "missing default visible:false in:\n{}",
            result.output
        );
        // contentItem: ColumnLayout always present.
        assert!(
            result.output.contains("contentItem: ColumnLayout {"),
            "missing contentItem ColumnLayout in:\n{}",
            result.output
        );
    }

    // -------- Test 47: HostDialog open slot drives visible --------

    /// `open: slot: is-open` lowers to `visible: isOpen` (bare
    /// identifier binding) — QML's `Popup.visible` is the open/close
    /// hook.
    #[test]
    fn host_dialog_open_slot_binds_visible() {
        let m = component("X", vec![slot("is-open", SlotType::Bool, false)], vec![]);
        let l = dialog_layout(
            vec![LayoutProp {
                name: "open".to_string(),
                value: LayoutPropValue::SlotRef("is-open".to_string()),
            }],
            vec![],
        );
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("visible: isOpen"),
            "missing visible:isOpen binding in:\n{}",
            result.output
        );
        // The default-false line must NOT appear when an `open` prop binds it.
        assert!(
            !result.output.contains("visible: false"),
            "default visible:false should be suppressed when open is bound:\n{}",
            result.output
        );
    }

    // -------- Test 48: HostDialog modal: true keyword --------

    /// `modal: true` (a compile-time keyword) lowers to `modal: true`.
    /// Same as the default, but pin the path so an authoring-explicit
    /// `modal: true` doesn't accidentally regress.
    #[test]
    fn host_dialog_modal_true_keyword() {
        let m = component("X", vec![], vec![]);
        let l = dialog_layout(
            vec![LayoutProp {
                name: "modal".to_string(),
                value: LayoutPropValue::Keyword("true".to_string()),
            }],
            vec![],
        );
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("modal: true"),
            "missing modal:true in:\n{}",
            result.output
        );
    }

    // -------- Test 49: HostDialog modal: false keyword --------

    /// `modal: false` (compile-time keyword) lowers to `modal: false`
    /// — the non-modal popover shape. UI29-1 §3.3 distinguishes this
    /// from modal explicitly.
    #[test]
    fn host_dialog_modal_false_keyword() {
        let m = component("X", vec![], vec![]);
        let l = dialog_layout(
            vec![LayoutProp {
                name: "modal".to_string(),
                value: LayoutPropValue::Keyword("false".to_string()),
            }],
            vec![],
        );
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("modal: false"),
            "missing modal:false in:\n{}",
            result.output
        );
        // Defensive — no `modal: true` should escape from the default
        // path when `modal: false` was explicitly bound.
        assert!(
            !result.output.contains("modal: true"),
            "modal:true should not appear when modal:false was bound:\n{}",
            result.output
        );
    }

    // -------- Test 50: HostDialog onClose wires onClosed --------

    /// `onClose: emit: onDismiss` lowers to `onClosed: dismiss()`. Note
    /// the Popup signal is past-tense `closed` (QML convention); the
    /// Mosaic emit name follows the `on` + present-tense convention
    /// (UI24 §5).
    #[test]
    fn host_dialog_on_close_wires_on_closed() {
        let m = component("X", vec![], vec![emit_decl("onDismiss", vec![])]);
        let l = dialog_layout(
            vec![LayoutProp {
                name: "onClose".to_string(),
                value: LayoutPropValue::EmitRef("onDismiss".to_string()),
            }],
            vec![],
        );
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("onClosed: dismiss()"),
            "missing onClosed signal call in:\n{}",
            result.output
        );
    }

    // -------- Test 51: HostDialog children render inside contentItem --------

    /// Author-supplied children render as the body of the
    /// `contentItem: ColumnLayout { ... }`. Verifies a `Text` child
    /// appears inside the contentItem block (positionally after the
    /// `ColumnLayout` opener and before the dialog's closing brace).
    #[test]
    fn host_dialog_children_render_inside_content_item() {
        let m = component("X", vec![], vec![]);
        let child = LayoutNode {
            tag: "Text".to_string(),
            part_name: None,
            props: vec![LayoutProp {
                name: "content".to_string(),
                value: LayoutPropValue::String("Hello dialog".to_string()),
            }],
            children: Vec::new(),
        };
        let l = dialog_layout(vec![], vec![child]);
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        // The contentItem ColumnLayout must precede the Text child.
        let content_pos = result
            .output
            .find("contentItem: ColumnLayout {")
            .expect("contentItem missing");
        let text_pos = result
            .output
            .find("text: \"Hello dialog\"")
            .expect("child Text missing");
        assert!(
            content_pos < text_pos,
            "child must appear inside contentItem in:\n{}",
            result.output
        );
    }

    // -------- Test 52: HostDialog title slot emits bold Text first --------

    /// A `title: slot: dialog-title` prop synthesises a bold `Text`
    /// element as the FIRST child of `contentItem`. Pinned because
    /// `Popup` has no native title slot — this is our convention.
    #[test]
    fn host_dialog_title_slot_emits_bold_text_first_child() {
        let m = component(
            "X",
            vec![slot("dialog-title", SlotType::Text, false)],
            vec![],
        );
        // Add an author child so we can pin the ordering: title Text
        // before the author's child.
        let body_child = LayoutNode {
            tag: "Text".to_string(),
            part_name: None,
            props: vec![LayoutProp {
                name: "content".to_string(),
                value: LayoutPropValue::String("body text".to_string()),
            }],
            children: Vec::new(),
        };
        let l = dialog_layout(
            vec![LayoutProp {
                name: "title".to_string(),
                value: LayoutPropValue::SlotRef("dialog-title".to_string()),
            }],
            vec![body_child],
        );
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();

        // The title Text must use a bare-identifier binding.
        assert!(
            result.output.contains("text: dialogTitle"),
            "missing title slot-ref binding in:\n{}",
            result.output
        );
        // The title row must carry font.bold: true.
        assert!(
            result.output.contains("font.bold: true"),
            "missing font.bold on title row in:\n{}",
            result.output
        );
        // Title Text must come before the body Text.
        let title_pos = result
            .output
            .find("text: dialogTitle")
            .expect("title Text missing");
        let body_pos = result
            .output
            .find("text: \"body text\"")
            .expect("body Text missing");
        assert!(
            title_pos < body_pos,
            "title must appear before body in:\n{}",
            result.output
        );
    }

    // -------- Test 53: dismiss-on-backdrop: false → escape-only --------

    /// `dismiss-on-backdrop: false` (compile-time keyword) lowers to
    /// `closePolicy: Popup.CloseOnEscape` — Esc still closes, but
    /// clicks outside the popup are ignored. The default (absent or
    /// `true`) keeps both Esc and outside-press handling.
    #[test]
    fn host_dialog_dismiss_on_backdrop_false_adjusts_close_policy() {
        let m = component("X", vec![], vec![]);
        let l = dialog_layout(
            vec![LayoutProp {
                name: "dismiss-on-backdrop".to_string(),
                value: LayoutPropValue::Keyword("false".to_string()),
            }],
            vec![],
        );
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("closePolicy: Popup.CloseOnEscape"),
            "missing escape-only closePolicy in:\n{}",
            result.output
        );
        // The combined policy must NOT appear.
        assert!(
            !result.output.contains("Popup.CloseOnPressOutsideParent"),
            "outside-press must be absent when dismiss-on-backdrop:false:\n{}",
            result.output
        );

        // Sanity: the default (absent prop) keeps the combined policy.
        let l_default = dialog_layout(vec![], vec![]);
        let r_default = from_pipeline(&m, &l_default, &empty_style("X")).unwrap();
        assert!(
            r_default.output.contains("Popup.CloseOnPressOutsideParent"),
            "default closePolicy must include outside-press in:\n{}",
            r_default.output
        );
    }

    // -------- Test 54: HostDialog triggers QtQuick.Controls import --------

    /// `HostDialog` lowers to `Popup`, which lives in
    /// `QtQuick.Controls`. Using a dialog must add the conditional
    /// Controls import — same gate as `HostButton` / `HostScroll`.
    #[test]
    fn host_dialog_triggers_qtquick_controls_import() {
        let m = component("X", vec![], vec![]);
        let l = dialog_layout(vec![], vec![]);
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("import QtQuick.Controls"),
            "Controls import missing when HostDialog used in:\n{}",
            result.output
        );
    }

    // -------- Test 55: HostDialog onOpen wires onOpened --------

    /// `onOpen: emit: onShow` lowers to `onOpened: show()`. Mirrors the
    /// onClose handling. Pinned separately so a regression on one
    /// signal direction doesn't slip through.
    #[test]
    fn host_dialog_on_open_wires_on_opened() {
        let m = component("X", vec![], vec![emit_decl("onShow", vec![])]);
        let l = dialog_layout(
            vec![LayoutProp {
                name: "onOpen".to_string(),
                value: LayoutPropValue::EmitRef("onShow".to_string()),
            }],
            vec![],
        );
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("onOpened: show()"),
            "missing onOpened signal call in:\n{}",
            result.output
        );
    }

    // =====================================================================
    // UI29-2 — HostCheckbox / HostRadio (QtQuick.Controls CheckBox/RadioButton)
    // =====================================================================

    /// Helper: a one-component layout def rooted at a `HostCheckbox`
    /// with the given props.
    fn checkbox_layout(props: Vec<LayoutProp>) -> LayoutDef {
        LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostCheckbox".to_string(),
                part_name: None,
                props,
                children: Vec::new(),
            },
        }
    }

    /// Helper: a one-component layout def rooted at a `HostRadio` with
    /// the given props.
    fn radio_layout(props: Vec<LayoutProp>) -> LayoutDef {
        LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostRadio".to_string(),
                part_name: None,
                props,
                children: Vec::new(),
            },
        }
    }

    /// Helper: a one-component layout def with N sibling `HostRadio`
    /// nodes under a `Row` root (#13007 — real usage's shape, e.g.
    /// `mosaic-pkg-deck-options`'s leech-action radios).
    fn radios_layout(radios: Vec<Vec<LayoutProp>>) -> LayoutDef {
        LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "Row".to_string(),
                part_name: None,
                props: Vec::new(),
                children: radios
                    .into_iter()
                    .map(|props| LayoutNode {
                        tag: "HostRadio".to_string(),
                        part_name: None,
                        props,
                        children: Vec::new(),
                    })
                    .collect(),
            },
        }
    }

    /// UI29-2 Qt test 1 — bare `HostCheckbox` emits a `CheckBox { }`
    /// block. No checked/label/disabled lines because none are bound.
    #[test]
    fn host_checkbox_empty_emits_bare_checkbox_block() {
        let m = component("X", vec![], vec![]);
        let l = checkbox_layout(vec![]);
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        let out = &result.output;
        assert!(
            out.contains("CheckBox {"),
            "expected CheckBox block, got:\n{out}"
        );
    }

    /// UI29-2 Qt test 2 — bare `HostCheckbox` triggers the
    /// QtQuick.Controls import (CheckBox lives in Controls 2).
    #[test]
    fn host_checkbox_triggers_qtquick_controls_import() {
        let m = component("X", vec![], vec![]);
        let l = checkbox_layout(vec![]);
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("import QtQuick.Controls"),
            "expected QtQuick.Controls import, got:\n{}",
            result.output
        );
    }

    /// UI29-2 Qt test 3 — `checked: slot: c` binds to `checked: c`
    /// (camelCased bare identifier per QML's property binding syntax).
    #[test]
    fn host_checkbox_checked_slot_binds_to_checked_attribute() {
        let m = component("X", vec![slot("is-checked", SlotType::Bool, true)], vec![]);
        let l = checkbox_layout(vec![LayoutProp {
            name: "checked".to_string(),
            value: LayoutPropValue::SlotRef("is-checked".to_string()),
        }]);
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("checked: isChecked"),
            "expected `checked: isChecked` binding, got:\n{}",
            result.output
        );
    }

    /// UI29-2 Qt test 4 — `disabled: slot: d` produces `enabled: !d`
    /// (polarity flip — same pattern HostButton uses).
    #[test]
    fn host_checkbox_disabled_slot_flips_to_enabled_negated() {
        let m = component("X", vec![slot("locked", SlotType::Bool, true)], vec![]);
        let l = checkbox_layout(vec![LayoutProp {
            name: "disabled".to_string(),
            value: LayoutPropValue::SlotRef("locked".to_string()),
        }]);
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("enabled: !locked"),
            "expected `enabled: !locked`, got:\n{}",
            result.output
        );
    }

    /// UI29-2 Qt test 5 — `label: "Agree"` binds to `text: "Agree"`.
    #[test]
    fn host_checkbox_string_label_binds_to_text_attribute() {
        let m = component("X", vec![], vec![]);
        let l = checkbox_layout(vec![LayoutProp {
            name: "label".to_string(),
            value: LayoutPropValue::String("Agree".to_string()),
        }]);
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("text: \"Agree\""),
            "expected `text: \"Agree\"`, got:\n{}",
            result.output
        );
    }

    /// UI29-2 Qt test 6 — `onToggle: emit: onChange` wires to Qt's
    /// `toggled(bool)` signal as `onToggled: change(checked)`. The
    /// `checked` parameter carries Qt's new-state value to the host.
    #[test]
    fn host_checkbox_on_toggle_emits_on_toggled_handler() {
        let m = component(
            "X",
            vec![],
            vec![emit_decl(
                "onChange",
                vec![EmitParam {
                    name: "checked".to_string(),
                    r#type: EmitPayloadType::Bool,
                }],
            )],
        );
        let l = checkbox_layout(vec![LayoutProp {
            name: "onToggle".to_string(),
            value: LayoutPropValue::EmitRef("onChange".to_string()),
        }]);
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("onToggled: change(checked)"),
            "expected `onToggled: change(checked)` handler, got:\n{}",
            result.output
        );
    }

    /// UI29-2 Qt test 7 — `indeterminate: slot: i` adds `tristate:
    /// true` plus a `checkState:` ternary that resolves to
    /// `Qt.PartiallyChecked` when the slot is truthy.
    #[test]
    fn host_checkbox_indeterminate_slot_adds_tristate_and_check_state() {
        let m = component("X", vec![slot("is-mixed", SlotType::Bool, true)], vec![]);
        let l = checkbox_layout(vec![LayoutProp {
            name: "indeterminate".to_string(),
            value: LayoutPropValue::SlotRef("is-mixed".to_string()),
        }]);
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        let out = &result.output;
        assert!(
            out.contains("tristate: true"),
            "expected `tristate: true`, got:\n{out}"
        );
        assert!(
            out.contains("checkState: isMixed ? Qt.PartiallyChecked"),
            "expected `checkState:` ternary, got:\n{out}"
        );
    }

    /// UI29-2 Qt test 8 — bare `HostRadio` emits a `RadioButton { }`
    /// block.
    #[test]
    fn host_radio_empty_emits_bare_radio_button_block() {
        let m = component("X", vec![], vec![]);
        let l = radio_layout(vec![]);
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("RadioButton {"),
            "expected RadioButton block, got:\n{}",
            result.output
        );
    }

    /// UI29-2 Qt test 9 — `group: "flavor"` is preserved as a
    /// `// group: flavor` line comment ahead of the RadioButton (no
    /// native QtQuick.Controls grouping in v1; reserved for UI29-2.1).
    #[test]
    fn host_radio_group_string_emits_comment() {
        let m = component("X", vec![], vec![]);
        let l = radio_layout(vec![LayoutProp {
            name: "group".to_string(),
            value: LayoutPropValue::String("flavor".to_string()),
        }]);
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("// group: flavor"),
            "expected `// group: flavor` comment, got:\n{}",
            result.output
        );
    }

    /// #13007 — 2 sibling `HostRadio`s sharing a literal `group:` value
    /// get real `ButtonGroup` wiring: one `ButtonGroup { id: ... }`
    /// object, and each radio's own block attaches
    /// `ButtonGroup.group: <id>` to it.
    #[test]
    fn host_radio_shared_group_gets_real_button_group_wiring() {
        let m = component("X", vec![], vec![]);
        let l = radios_layout(vec![
            vec![LayoutProp {
                name: "group".to_string(),
                value: LayoutPropValue::String("flavor".to_string()),
            }],
            vec![LayoutProp {
                name: "group".to_string(),
                value: LayoutPropValue::String("flavor".to_string()),
            }],
        ]);
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            out.contains("ButtonGroup { id: g_flavor }"),
            "expected a synthesized ButtonGroup, got:\n{out}"
        );
        assert_eq!(
            out.matches("ButtonGroup.group: g_flavor").count(),
            2,
            "expected both radios to attach to the group, got:\n{out}"
        );
        // The comment stays too — it documents the authored value even
        // though it's now backed by real behavior.
        assert!(out.contains("// group: flavor"));
    }

    /// #13007 — a lone `HostRadio` (no same-group sibling) keeps the
    /// pre-#13007 comment-only behavior: nothing to be exclusive with.
    #[test]
    fn host_radio_lone_group_member_gets_no_button_group() {
        let m = component("X", vec![], vec![]);
        let l = radios_layout(vec![vec![LayoutProp {
            name: "group".to_string(),
            value: LayoutPropValue::String("flavor".to_string()),
        }]]);
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            !out.contains("ButtonGroup"),
            "expected no ButtonGroup for a lone radio, got:\n{out}"
        );
    }

    /// #13007 — two radios with *different* literal `group:` values
    /// each get their own `ButtonGroup`, not one shared group.
    #[test]
    fn host_radio_two_distinct_groups_get_separate_button_groups() {
        let m = component("X", vec![], vec![]);
        let l = radios_layout(vec![
            vec![LayoutProp {
                name: "group".to_string(),
                value: LayoutPropValue::String("a".to_string()),
            }],
            vec![LayoutProp {
                name: "group".to_string(),
                value: LayoutPropValue::String("a".to_string()),
            }],
            vec![LayoutProp {
                name: "group".to_string(),
                value: LayoutPropValue::String("b".to_string()),
            }],
            vec![LayoutProp {
                name: "group".to_string(),
                value: LayoutPropValue::String("b".to_string()),
            }],
        ]);
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(out.contains("ButtonGroup { id: g_a }"), "got:\n{out}");
        assert!(out.contains("ButtonGroup { id: g_b }"), "got:\n{out}");
        assert_eq!(out.matches("ButtonGroup.group: g_a").count(), 2);
        assert_eq!(out.matches("ButtonGroup.group: g_b").count(), 2);
    }

    /// #13007 — a `slot:`-bound group can't be bucketed at compile
    /// time, so it keeps the pre-#13007 comment-only behavior even with
    /// a sibling present.
    #[test]
    fn host_radio_slot_bound_group_never_gets_button_group() {
        let m = component("X", vec![slot("g", SlotType::Text, true)], vec![]);
        let l = radios_layout(vec![
            vec![LayoutProp {
                name: "group".to_string(),
                value: LayoutPropValue::SlotRef("g".to_string()),
            }],
            vec![LayoutProp {
                name: "group".to_string(),
                value: LayoutPropValue::SlotRef("g".to_string()),
            }],
        ]);
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            !out.contains("ButtonGroup"),
            "expected no ButtonGroup for a slot-bound group, got:\n{out}"
        );
    }

    /// UI29-2 Qt test 10 — regression: a `group:` string with a newline
    /// must not break out of the `//` line comment. Mirrors the
    /// SwiftUI backend's defense.
    #[test]
    fn host_radio_group_with_newline_is_neutralised_in_comment() {
        let m = component("X", vec![], vec![]);
        let l = radio_layout(vec![LayoutProp {
            name: "group".to_string(),
            value: LayoutPropValue::String("x\nimport Evil 1.0".to_string()),
        }]);
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        let comment_line = result
            .output
            .lines()
            .find(|l| l.contains("// group:"))
            .expect("group comment present");
        assert!(
            comment_line.contains("import Evil"),
            "newline injection must be neutralised — `import Evil` must \
             stay on the same line as `// group:`, got line:\n{comment_line}"
        );
        assert!(
            !result.output.contains("\nimport Evil"),
            "found raw newline + `import Evil` — vector still open:\n{}",
            result.output
        );
    }

    /// UI29-2 Qt test 11 — `onSelect: emit: onPick` + `value:
    /// "vanilla"` wires to Qt's `checkedChanged()` signal with a
    /// positive-transition gate. The dispatch fires `pick("vanilla")`
    /// only when `checked` is true.
    #[test]
    fn host_radio_on_select_wires_on_checked_changed_with_positive_gate() {
        let m = component(
            "X",
            vec![],
            vec![emit_decl(
                "onPick",
                vec![EmitParam {
                    name: "value".to_string(),
                    r#type: EmitPayloadType::Text,
                }],
            )],
        );
        let l = radio_layout(vec![
            LayoutProp {
                name: "value".to_string(),
                value: LayoutPropValue::String("vanilla".to_string()),
            },
            LayoutProp {
                name: "onSelect".to_string(),
                value: LayoutPropValue::EmitRef("onPick".to_string()),
            },
        ]);
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result
                .output
                .contains("onCheckedChanged: if (checked) pick(\"vanilla\")"),
            "expected positive-gated dispatch, got:\n{}",
            result.output
        );
    }

    /// UI29-2 Qt test 12 — `value: slot: v` flows the camelCased slot
    /// identifier directly into the dispatch payload.
    #[test]
    fn host_radio_value_slot_flows_into_dispatch_payload() {
        let m = component(
            "X",
            vec![slot("radio-value", SlotType::Text, true)],
            vec![emit_decl(
                "onPick",
                vec![EmitParam {
                    name: "value".to_string(),
                    r#type: EmitPayloadType::Text,
                }],
            )],
        );
        let l = radio_layout(vec![
            LayoutProp {
                name: "value".to_string(),
                value: LayoutPropValue::SlotRef("radio-value".to_string()),
            },
            LayoutProp {
                name: "onSelect".to_string(),
                value: LayoutPropValue::EmitRef("onPick".to_string()),
            },
        ]);
        let result = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            result.output.contains("if (checked) pick(radioValue)"),
            "expected dispatch with bare `radioValue`, got:\n{}",
            result.output
        );
    }

    // =====================================================================
    // UI29-4 — HostLink / HostTooltip / HostNumberInput (Qt)
    // =====================================================================

    /// UI29-4 Qt test 1 — bare `HostLink href + label` lowers to a
    /// rich-text `Text` element with an `<a>` tag in the body and an
    /// onLinkActivated handler that opens the URL externally.
    #[test]
    fn host_link_string_href_and_label_emits_rich_text_anchor() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostLink".to_string(),
                part_name: None,
                props: vec![
                    LayoutProp {
                        name: "href".to_string(),
                        value: LayoutPropValue::String("https://example.com".to_string()),
                    },
                    LayoutProp {
                        name: "label".to_string(),
                        value: LayoutPropValue::String("Click me".to_string()),
                    },
                ],
                children: Vec::new(),
            },
        };
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        let out = &r.output;
        assert!(out.contains("Text {"), "expected `Text {{`, got:\n{out}");
        assert!(
            out.contains("textFormat: Text.RichText"),
            "expected `textFormat: Text.RichText`, got:\n{out}"
        );
        assert!(
            out.contains("<a href="),
            "expected anchor in rich-text body, got:\n{out}"
        );
        assert!(out.contains("Click me"));
        assert!(
            out.contains("Qt.openUrlExternally(link)"),
            "expected open-external handler, got:\n{out}"
        );
        // HostLink is the one deliberate rich-text Text; the plain-text rule
        // for data Text must not reach it (two textFormat lines would leave
        // the winner up to QML's last-assignment order).
        assert!(!out.contains("Text.PlainText"), "HostLink stays rich text:\n{out}");
        assert_eq!(out.matches("textFormat:").count(), 1);
    }

    /// #13052: a `HostLink.href` literal using a disallowed URI scheme
    /// must be rejected at compile time when it can reach
    /// `Qt.openUrlExternally` (the default, `external` not `false`) --
    /// mirrors the XAML `NavigateUri` fix (#12038).
    #[test]
    fn host_link_disallowed_scheme_href_is_rejected() {
        for hostile in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "vbscript:msgbox(1)",
            "no-scheme-at-all",
        ] {
            let m = component("X", vec![], vec![]);
            let l = LayoutDef {
                component_name: "X".to_string(),
                root: LayoutNode {
                    tag: "HostLink".to_string(),
                    part_name: None,
                    props: vec![LayoutProp {
                        name: "href".to_string(),
                        value: LayoutPropValue::String(hostile.to_string()),
                    }],
                    children: Vec::new(),
                },
            };
            let err = from_pipeline(&m, &l, &empty_style("X")).unwrap_err();
            assert!(
                matches!(err, PipelineEmitError::UnsafeUriScheme(ref h) if h == hostile),
                "expected UnsafeUriScheme for {hostile:?}, got: {err:?}"
            );
        }
    }

    /// #13052: allowed schemes (including case-insensitively) still
    /// compile to the same `Qt.openUrlExternally` shape as before.
    #[test]
    fn host_link_allowed_scheme_hrefs_still_emit_anchor() {
        for allowed in [
            "http://example.com",
            "https://example.com",
            "HTTPS://example.com",
            "mailto:hello@example.com",
        ] {
            let m = component("X", vec![], vec![]);
            let l = LayoutDef {
                component_name: "X".to_string(),
                root: LayoutNode {
                    tag: "HostLink".to_string(),
                    part_name: None,
                    props: vec![LayoutProp {
                        name: "href".to_string(),
                        value: LayoutPropValue::String(allowed.to_string()),
                    }],
                    children: Vec::new(),
                },
            };
            let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
            assert!(
                r.output.contains("Qt.openUrlExternally(link)"),
                "expected {allowed:?} to still compile, got:\n{}",
                r.output
            );
        }
    }

    /// #13052: a routing placeholder like `href: "#"` or a relative
    /// path stays valid when `external: false`, since that path never
    /// reaches `Qt.openUrlExternally` -- the href there is cosmetic
    /// rich-text only, dispatch handles the actual navigation.
    #[test]
    fn host_link_no_scheme_href_stays_valid_with_external_false() {
        let m = component("X", vec![], vec![emit_decl("onNavigate", vec![])]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostLink".to_string(),
                part_name: None,
                props: vec![
                    LayoutProp {
                        name: "href".to_string(),
                        value: LayoutPropValue::String("#".to_string()),
                    },
                    LayoutProp {
                        name: "external".to_string(),
                        value: LayoutPropValue::Keyword("false".to_string()),
                    },
                    LayoutProp {
                        name: "onActivate".to_string(),
                        value: LayoutPropValue::EmitRef("onNavigate".to_string()),
                    },
                ],
                children: Vec::new(),
            },
        };
        let r = from_pipeline(&m, &l, &empty_style("X"));
        assert!(
            r.is_ok(),
            "expected `href: \"#\"` with external:false to compile, got: {r:?}"
        );
    }

    /// #13052 security-review finding: `external: false` alone is NOT
    /// a safe exemption from scheme validation. Per `handler_body`'s
    /// match, `external: false` WITHOUT `onActivate` still falls to
    /// the `(_, None) => Qt.openUrlExternally(link)` arm -- only the
    /// combination of `external: false` AND `onActivate` present is
    /// truly dispatch-only. A disallowed-scheme href with
    /// `external: false` and no `onActivate` must still be rejected.
    #[test]
    fn host_link_disallowed_scheme_href_rejected_with_external_false_and_no_on_activate() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostLink".to_string(),
                part_name: None,
                props: vec![
                    LayoutProp {
                        name: "href".to_string(),
                        value: LayoutPropValue::String("javascript:alert(1)".to_string()),
                    },
                    LayoutProp {
                        name: "external".to_string(),
                        value: LayoutPropValue::Keyword("false".to_string()),
                    },
                ],
                children: Vec::new(),
            },
        };
        let err = from_pipeline(&m, &l, &empty_style("X")).unwrap_err();
        assert!(
            matches!(err, PipelineEmitError::UnsafeUriScheme(ref h) if h == "javascript:alert(1)"),
            "expected UnsafeUriScheme even with external:false and no onActivate \
             (that combination still reaches Qt.openUrlExternally), got: {err:?}"
        );
    }

    /// #13052 security-review finding: a scheme hidden behind leading
    /// whitespace or an embedded tab/CR/LF must still be rejected --
    /// a naive scan sees no alphabetic first character and
    /// misclassifies it as "no scheme, therefore safe," but Qt's own
    /// URL handling normalizes that whitespace away just like a
    /// browser does, so it's really a disallowed scheme.
    #[test]
    fn host_link_scheme_hidden_by_whitespace_is_still_rejected() {
        for hostile in [
            " javascript:alert(1)",
            "java\tscript:alert(1)",
            "java\nscript:alert(1)",
            "\tjavascript:alert(1)",
        ] {
            let m = component("X", vec![], vec![]);
            let l = LayoutDef {
                component_name: "X".to_string(),
                root: LayoutNode {
                    tag: "HostLink".to_string(),
                    part_name: None,
                    props: vec![LayoutProp {
                        name: "href".to_string(),
                        value: LayoutPropValue::String(hostile.to_string()),
                    }],
                    children: Vec::new(),
                },
            };
            let err = from_pipeline(&m, &l, &empty_style("X")).unwrap_err();
            assert!(
                matches!(err, PipelineEmitError::UnsafeUriScheme(ref h) if h == hostile),
                "expected UnsafeUriScheme for whitespace-obscured {hostile:?}, got: {err:?}"
            );
        }
    }

    /// UI29-4 Qt test 1a — SECURITY REGRESSION: a `\` or `"` in the
    /// author's `label` must not break out of the QML string literal
    /// or the inner HTML attribute. The 2-layer escape (HTML
    /// entities for `&<>"`, then escape_qml_string for backslash +
    /// double-quote at the QML layer) closes both vectors.
    #[test]
    fn host_link_with_backslash_and_quote_in_label_is_escaped() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostLink".to_string(),
                part_name: None,
                props: vec![
                    LayoutProp {
                        name: "href".to_string(),
                        value: LayoutPropValue::String("https://example.com".to_string()),
                    },
                    LayoutProp {
                        name: "label".to_string(),
                        value: LayoutPropValue::String("x\"\\evil".to_string()),
                    },
                ],
                children: Vec::new(),
            },
        };
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        let out = &r.output;
        // The label's `"` must be HTML-entity-encoded as `&quot;`
        // (not left as `"` which would break the inner attribute
        // OR be QML-escaped as `\"` which would silently introduce
        // a literal `"` into the rendered text).
        assert!(
            out.contains("&quot;"),
            "expected `\"` to be HTML-entity encoded as &quot;, got:\n{out}"
        );
        // The label's `\` must be QML-escaped as `\\` to avoid
        // eating the closing quote of the QML literal.
        assert!(
            out.contains("\\\\"),
            "expected backslash to be QML-escaped as \\\\, got:\n{out}"
        );
    }

    /// UI29-4 Qt test 2 — `external: false` + `onActivate: emit:
    /// onNavigate` makes `onLinkActivated` dispatch the emit only
    /// (no external open), so the host's QML router takes over.
    #[test]
    fn host_link_external_false_with_on_activate_dispatches_only() {
        let m = component("X", vec![], vec![emit_decl("onNavigate", vec![])]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostLink".to_string(),
                part_name: None,
                props: vec![
                    LayoutProp {
                        name: "href".to_string(),
                        value: LayoutPropValue::String("/about".to_string()),
                    },
                    LayoutProp {
                        name: "external".to_string(),
                        value: LayoutPropValue::Keyword("false".to_string()),
                    },
                    LayoutProp {
                        name: "onActivate".to_string(),
                        value: LayoutPropValue::EmitRef("onNavigate".to_string()),
                    },
                ],
                children: Vec::new(),
            },
        };
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            r.output.contains("onLinkActivated: navigate()"),
            "expected dispatch-only handler, got:\n{}",
            r.output
        );
        assert!(
            !r.output.contains("Qt.openUrlExternally"),
            "external open must NOT be present in in-app routing mode, got:\n{}",
            r.output
        );
    }

    /// UI29-4 Qt test 3 — a link inside an indexed `For` dispatches
    /// the row index and renders the row item as its label.
    #[test]
    fn host_link_inside_indexed_for_dispatches_index_payload() {
        let m = component(
            "Nav",
            vec![slot(
                "items",
                SlotType::List(Box::new(ListInnerType::Text)),
                true,
            )],
            vec![emit_decl(
                "onSelect",
                vec![EmitParam {
                    name: "index".to_string(),
                    r#type: EmitPayloadType::Number,
                }],
            )],
        );
        let l = LayoutDef {
            component_name: "Nav".to_string(),
            root: LayoutNode {
                tag: "For".to_string(),
                part_name: None,
                props: vec![
                    LayoutProp {
                        name: "each".to_string(),
                        value: LayoutPropValue::SlotRef("items".to_string()),
                    },
                    LayoutProp {
                        name: "as".to_string(),
                        value: LayoutPropValue::Keyword("item".to_string()),
                    },
                    LayoutProp {
                        name: "index".to_string(),
                        value: LayoutPropValue::Keyword("i".to_string()),
                    },
                ],
                children: vec![LayoutNode {
                    tag: "HostLink".to_string(),
                    part_name: None,
                    props: vec![
                        LayoutProp {
                            name: "href".to_string(),
                            value: LayoutPropValue::String("#".to_string()),
                        },
                        LayoutProp {
                            name: "label".to_string(),
                            value: LayoutPropValue::Keyword("item".to_string()),
                        },
                        LayoutProp {
                            name: "external".to_string(),
                            value: LayoutPropValue::Keyword("false".to_string()),
                        },
                        LayoutProp {
                            name: "onActivate".to_string(),
                            value: LayoutPropValue::EmitRef("onSelect".to_string()),
                        },
                    ],
                    children: Vec::new(),
                }],
            },
        };
        let r = from_pipeline(&m, &l, &empty_style("Nav")).unwrap();
        assert!(
            r.output.contains("onLinkActivated: select(i)"),
            "expected HostLink to dispatch For index, got:\n{}",
            r.output
        );
        assert!(
            r.output.contains("\"<a href=\\\"#\\\">\" + String(item)"),
            "expected HostLink label to use For item binding, got:\n{}",
            r.output
        );
    }

    /// UI29-4 Qt test 4 — `HostTooltip` lowers to an `Item` wrapping
    /// the child with `ToolTip.text` + `HoverHandler` to drive
    /// visibility. The wrapped child (a Text in this fixture) is
    /// recursed-through normally.
    #[test]
    fn host_tooltip_wraps_child_in_item_with_tooltip_text() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostTooltip".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "text".to_string(),
                    value: LayoutPropValue::String("Click to submit".to_string()),
                }],
                children: vec![LayoutNode {
                    tag: "Text".to_string(),
                    part_name: None,
                    props: vec![LayoutProp {
                        name: "content".to_string(),
                        value: LayoutPropValue::String("Submit".to_string()),
                    }],
                    children: Vec::new(),
                }],
            },
        };
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        let out = &r.output;
        assert!(out.contains("Item {"), "expected `Item {{`, got:\n{out}");
        assert!(
            out.contains("ToolTip.text: \"Click to submit\""),
            "expected ToolTip.text, got:\n{out}"
        );
        assert!(
            out.contains("ToolTip.visible: hoverHandler.hovered"),
            "expected hover-driven visibility, got:\n{out}"
        );
        assert!(
            out.contains("HoverHandler { id: hoverHandler }"),
            "expected HoverHandler, got:\n{out}"
        );
    }

    #[test]
    fn host_navigation_split_lowers_to_native_split_view() {
        let m = component("Shell", vec![], vec![]);
        let l = LayoutDef {
            component_name: "Shell".to_string(),
            root: LayoutNode {
                tag: "HostNavigationSplit".to_string(),
                part_name: Some("app-shell".to_string()),
                props: vec![
                    LayoutProp {
                        name: "pane-title".to_string(),
                        value: LayoutPropValue::String("Projects".to_string()),
                    },
                    LayoutProp {
                        name: "pane-width".to_string(),
                        value: LayoutPropValue::Number(236.0),
                    },
                    LayoutProp {
                        name: "collapse".to_string(),
                        value: LayoutPropValue::Keyword("auto".to_string()),
                    },
                ],
                children: vec![
                    LayoutNode {
                        tag: "Column".to_string(),
                        part_name: Some("pane".to_string()),
                        props: vec![],
                        children: vec![LayoutNode {
                            tag: "Text".to_string(),
                            part_name: None,
                            props: vec![LayoutProp {
                                name: "content".to_string(),
                                value: LayoutPropValue::String("Pane".to_string()),
                            }],
                            children: vec![],
                        }],
                    },
                    LayoutNode {
                        tag: "Column".to_string(),
                        part_name: Some("detail".to_string()),
                        props: vec![],
                        children: vec![LayoutNode {
                            tag: "Text".to_string(),
                            part_name: None,
                            props: vec![LayoutProp {
                                name: "content".to_string(),
                                value: LayoutPropValue::String("Detail".to_string()),
                            }],
                            children: vec![],
                        }],
                    },
                ],
            },
        };

        let result = from_pipeline(&m, &l, &empty_style("Shell")).unwrap();
        let out = result.output;
        assert!(out.contains("import QtQuick.Controls"));
        assert!(out.contains("SplitView {"));
        assert!(out.contains("objectName: \"app-shell\""));
        assert!(out.contains("SplitView.preferredWidth: 236"));
        assert!(out.contains("Accessible.role: Accessible.Pane"));
        assert!(out.contains("Accessible.name: \"Projects\""));
        assert!(out.contains("SplitView.fillWidth: true"));
        // Three now, not two: the pane and the detail subtrees, plus the
        // `SplitView` itself (#15833 -- without its own anchor the split
        // measured 0 x 0 and drew nothing).
        assert_eq!(out.matches("anchors.fill: parent").count(), 3);
        assert!(out.find("text: \"Pane\"").unwrap() < out.find("text: \"Detail\"").unwrap());
    }

    /// #15833 -- a root `SplitView` must be anchored to the component
    /// wrapper, and must NOT rely on `Layout.fillWidth`.
    ///
    /// `Layout.fillWidth` / `Layout.fillHeight` are `QtQuick.Layouts`
    /// attached properties: inside a plain `Item` -- which is exactly what
    /// this emitter generates as the component root -- QML accepts them and
    /// ignores them, with no warning. `SplitView` derives no implicit size
    /// from its panes either, so the split had no size from any source and
    /// laid out to 0 x 0 at every window size, drawing nothing at all.
    ///
    /// The rendered-size check in `code/scripts/qt-navigation-split-render-check.qml`
    /// is what actually measures this; the CI Qt lane runs it. This test is
    /// the cheap guard that fails in seconds without a Qt toolchain.
    #[test]
    fn root_navigation_split_is_anchored_not_layout_filled() {
        let m = component("Shell", vec![], vec![]);
        let pane = |part: &str, text: &str| LayoutNode {
            tag: "Column".to_string(),
            part_name: Some(part.to_string()),
            props: vec![],
            children: vec![LayoutNode {
                tag: "Text".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "content".to_string(),
                    value: LayoutPropValue::String(text.to_string()),
                }],
                children: vec![],
            }],
        };
        let l = LayoutDef {
            component_name: "Shell".to_string(),
            root: LayoutNode {
                tag: "HostNavigationSplit".to_string(),
                part_name: Some("app-shell".to_string()),
                props: vec![LayoutProp {
                    name: "pane-title".to_string(),
                    value: LayoutPropValue::String("Projects".to_string()),
                }],
                children: vec![pane("pane", "Pane"), pane("detail", "Detail")],
            },
        };

        let out = from_pipeline(&m, &l, &empty_style("Shell")).unwrap().output;

        // Isolate the SplitView's own property block: from its opening
        // brace to the first nested `Item {`.
        let split_at = out.find("SplitView {").expect("a SplitView");
        let body_end = out[split_at..]
            .find("Item {")
            .map(|offset| split_at + offset)
            .expect("the pane Item");
        let split_body = &out[split_at..body_end];

        assert!(
            split_body.contains("anchors.fill: parent"),
            "the root split must take its size from the component wrapper:\n{split_body}"
        );
        assert!(
            !split_body.contains("Layout.fillWidth"),
            "Layout.fillWidth is inert outside a Layout and disguised the zero size:\n{split_body}"
        );
        assert!(
            !split_body.contains("Layout.fillHeight"),
            "Layout.fillHeight is inert outside a Layout and disguised the zero size:\n{split_body}"
        );
    }

    #[test]
    fn host_navigation_split_uses_dynamic_accessible_title() {
        let m = component(
            "Shell",
            vec![slot("pane-title", SlotType::Text, true)],
            vec![],
        );
        let l = LayoutDef {
            component_name: "Shell".to_string(),
            root: LayoutNode {
                tag: "HostNavigationSplit".to_string(),
                part_name: None,
                props: vec![
                    LayoutProp {
                        name: "pane-title".to_string(),
                        value: LayoutPropValue::SlotRef("pane-title".to_string()),
                    },
                    LayoutProp {
                        name: "collapse".to_string(),
                        value: LayoutPropValue::Keyword("never".to_string()),
                    },
                ],
                children: vec![
                    LayoutNode {
                        tag: "Column".to_string(),
                        part_name: None,
                        props: vec![],
                        children: vec![],
                    },
                    LayoutNode {
                        tag: "Column".to_string(),
                        part_name: None,
                        props: vec![],
                        children: vec![],
                    },
                ],
            },
        };

        let out = from_pipeline(&m, &l, &empty_style("Shell")).unwrap().output;
        assert!(out.contains("Accessible.name: mosaicRoot.paneTitle"));
    }

    #[test]
    fn host_slider_lowers_native_range_step_disabled_and_events() {
        let m = component(
            "Slider",
            vec![
                slot("value", SlotType::Number, true),
                slot("disabled", SlotType::Bool, true),
                slot("label", SlotType::Text, true),
                slot("step", SlotType::Number, true),
            ],
            vec![
                EmitDecl {
                    name: "onChange".to_string(),
                    params: vec![mosmodel_compiler::EmitParam {
                        name: "value".to_string(),
                        r#type: EmitPayloadType::Number,
                    }],
                },
                EmitDecl {
                    name: "onCommit".to_string(),
                    params: vec![mosmodel_compiler::EmitParam {
                        name: "value".to_string(),
                        r#type: EmitPayloadType::Number,
                    }],
                },
            ],
        );
        let l = LayoutDef {
            component_name: "Slider".to_string(),
            root: LayoutNode {
                tag: "HostSlider".to_string(),
                part_name: None,
                props: vec![
                    LayoutProp {
                        name: "value".to_string(),
                        value: LayoutPropValue::SlotRef("value".to_string()),
                    },
                    LayoutProp {
                        name: "min".to_string(),
                        value: LayoutPropValue::Number(0.0),
                    },
                    LayoutProp {
                        name: "max".to_string(),
                        value: LayoutPropValue::Number(100.0),
                    },
                    LayoutProp {
                        name: "step".to_string(),
                        value: LayoutPropValue::SlotRef("step".to_string()),
                    },
                    LayoutProp {
                        name: "disabled".to_string(),
                        value: LayoutPropValue::SlotRef("disabled".to_string()),
                    },
                    LayoutProp {
                        name: "a11y-label".to_string(),
                        value: LayoutPropValue::SlotRef("label".to_string()),
                    },
                    LayoutProp {
                        name: "onChange".to_string(),
                        value: LayoutPropValue::EmitRef("onChange".to_string()),
                    },
                    LayoutProp {
                        name: "onCommit".to_string(),
                        value: LayoutPropValue::EmitRef("onCommit".to_string()),
                    },
                ],
                children: vec![],
            },
        };
        let out = from_pipeline(&m, &l, &empty_style("Slider"))
            .expect("emit native Qt slider")
            .output;
        assert!(out.contains("import QtQuick.Controls as MosaicControls"));
        assert!(out.contains("MosaicControls.Slider {"));
        assert!(out.contains("value: mosaicRoot.value"));
        assert!(out.contains("from: 0"));
        assert!(out.contains("to: 100"));
        assert!(out.contains("stepSize: mosaicRoot.step"));
        assert!(out.contains("Accessible.name: label"));
        assert!(out.contains("snapMode: stepSize > 0 ? MosaicControls.Slider.SnapAlways : MosaicControls.Slider.NoSnap"));
        assert!(out.contains("enabled: !mosaicRoot.disabled"));
        assert!(out.contains("onMoved: mosaicRoot.change(value)"));
        assert!(out.contains("onPressedChanged: if (!pressed) mosaicRoot.commit(value)"));
    }

    #[test]
    fn host_slider_step_zero_is_continuous() {
        let m = component("Opacity", vec![], vec![]);
        let l = LayoutDef {
            component_name: "Opacity".to_string(),
            root: LayoutNode {
                tag: "HostSlider".to_string(),
                part_name: None,
                props: vec![
                    LayoutProp {
                        name: "step".to_string(),
                        value: LayoutPropValue::Number(0.0),
                    },
                    LayoutProp {
                        name: "a11y-label".to_string(),
                        value: LayoutPropValue::String("Opacity".to_string()),
                    },
                ],
                children: vec![],
            },
        };
        let out = from_pipeline(&m, &l, &empty_style("Opacity"))
            .expect("emit continuous Qt slider")
            .output;
        assert!(out.contains("stepSize: 0"));
        assert!(out.contains("Accessible.name: \"Opacity\""));
        assert!(!out.contains("snapMode:"));
        assert!(!out.contains("onMoved:"));
        assert!(!out.contains("onPressedChanged:"));
    }

    /// #13176 — literal `value:` and a sized `ring-circle` part lower to
    /// a hand-drawn determinate arc: `Shape`/`ShapePath`/`PathAngleArc`
    /// via `QtQuick.Shapes`, no wrapper `Item`/`id`, sized through the
    /// same `implicitWidth`/`implicitHeight` style-map lookup every
    /// other primitive gets.
    #[test]
    fn host_progress_ring_lowers_to_determinate_arc() {
        let style = StyleDef {
            component_name: "Ring".to_string(),
            parts: vec![PartStyle {
                name: "ring-circle".to_string(),
                base: vec![sp("width", "34px"), sp("height", "34px")],
                transitions: vec![],
                states: vec![],
            }],
        };
        let l = LayoutDef {
            component_name: "Ring".to_string(),
            root: LayoutNode {
                tag: "HostProgressRing".to_string(),
                part_name: Some("ring-circle".to_string()),
                props: vec![LayoutProp {
                    name: "value".to_string(),
                    value: LayoutPropValue::Number(42.0),
                }],
                children: vec![],
            },
        };
        let m = component("Ring", vec![], vec![]);
        let out = from_pipeline(&m, &l, &style)
            .expect("emit native Qt progress ring")
            .output;

        assert!(out.contains("import QtQuick.Shapes"));
        assert!(out.contains("Shape {"));
        assert!(out.contains("property real value: 42"));
        assert!(out.contains("width: 34"));
        assert!(out.contains("height: 34"));
        assert!(out.contains("Layout.preferredWidth: 34"));
        assert!(out.contains("Layout.preferredHeight: 34"));
        assert!(out.contains("Accessible.role: Accessible.ProgressBar"));
        assert!(out.contains("ShapePath {"));
        assert!(out.contains("PathAngleArc {"));
        assert!(out.contains("centerX: 17"));
        assert!(out.contains("centerY: 17"));
        assert!(out.contains("radiusX: 15.5"));
        assert!(out.contains("radiusY: 15.5"));
        assert!(out.contains("startAngle: -90"));
        assert!(out.contains("sweepAngle: 360 * (42) / 100"));
    }

    /// #13176 — `value:` MUST support live `SlotRef` binding from day
    /// one (unlike `Path`'s coordinate props): the whole point is
    /// rendering a live `ring-percent-value`.
    #[test]
    fn host_progress_ring_value_accepts_slot_binding() {
        let m = component("Ring", vec![slot("percent", SlotType::Number, true)], vec![]);
        let l = LayoutDef {
            component_name: "Ring".to_string(),
            root: LayoutNode {
                tag: "HostProgressRing".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "value".to_string(),
                    value: LayoutPropValue::SlotRef("percent".to_string()),
                }],
                children: vec![],
            },
        };
        let out = from_pipeline(&m, &l, &empty_style("Ring")).unwrap().output;
        assert!(out.contains("property real value: mosaicRoot.percent"));
        assert!(out.contains("sweepAngle: 360 * (mosaicRoot.percent) / 100"));
    }

    /// Without a `ring-circle` (or any) part style, the ring falls back
    /// to TaskApp's own 34px `ring-circle` size rather than an
    /// implicit/unset (and therefore invisible) 0×0 arc — there is no
    /// native-widget default to fall back on here, unlike XAML/Flutter/
    /// Compose's real ring controls.
    #[test]
    fn host_progress_ring_without_size_style_falls_back_to_34px() {
        let m = component("Ring", vec![], vec![]);
        let l = LayoutDef {
            component_name: "Ring".to_string(),
            root: LayoutNode {
                tag: "HostProgressRing".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "value".to_string(),
                    value: LayoutPropValue::Number(50.0),
                }],
                children: vec![],
            },
        };
        let out = from_pipeline(&m, &l, &empty_style("Ring")).unwrap().output;
        assert!(out.contains("width: 34"));
        assert!(out.contains("height: 34"));
        assert!(out.contains("centerX: 17"));
        assert!(out.contains("radiusX: 15.5"));
    }

    #[test]
    fn host_progress_ring_missing_value_is_a_clear_error() {
        let m = component("Ring", vec![], vec![]);
        let l = LayoutDef {
            component_name: "Ring".to_string(),
            root: LayoutNode {
                tag: "HostProgressRing".to_string(),
                part_name: None,
                props: vec![],
                children: vec![],
            },
        };
        let err = from_pipeline(&m, &l, &empty_style("Ring")).unwrap_err();
        assert!(matches!(err, PipelineEmitError::UnknownPrimitive(msg) if msg.contains("value")));
    }

    #[test]
    fn host_progress_ring_a11y_label_lowers_to_accessible_name() {
        let m = component("Ring", vec![], vec![]);
        let l = LayoutDef {
            component_name: "Ring".to_string(),
            root: LayoutNode {
                tag: "HostProgressRing".to_string(),
                part_name: None,
                props: vec![
                    LayoutProp {
                        name: "value".to_string(),
                        value: LayoutPropValue::Number(75.0),
                    },
                    LayoutProp {
                        name: "a11y-label".to_string(),
                        value: LayoutPropValue::String("Workspace progress".to_string()),
                    },
                ],
                children: vec![],
            },
        };
        let out = from_pipeline(&m, &l, &empty_style("Ring")).unwrap().output;
        assert!(out.contains("Accessible.name: \"Workspace progress\""));
    }

    /// A layout using `HostProgressRing` without any `Path` `line`/
    /// `curve`/`arc` must still get `import QtQuick.Shapes` — the ring
    /// always needs it, unlike `Path`, where only some `kind`s do.
    #[test]
    fn host_progress_ring_alone_imports_shapes() {
        let m = component("Ring", vec![], vec![]);
        let l = LayoutDef {
            component_name: "Ring".to_string(),
            root: LayoutNode {
                tag: "HostProgressRing".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "value".to_string(),
                    value: LayoutPropValue::Number(10.0),
                }],
                children: vec![],
            },
        };
        let out = from_pipeline(&m, &l, &empty_style("Ring")).unwrap().output;
        assert!(out.contains("import QtQuick.Shapes"));
    }

    /// A layout using neither `Path` nor `HostProgressRing` must not pay
    /// for the `QtQuick.Shapes` import.
    #[test]
    fn layout_without_path_or_progress_ring_gets_no_shapes_import() {
        let m = component("X", vec![], vec![]);
        let l = single_box_layout("X");
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(!out.contains("import QtQuick.Shapes"));
    }

    /// UI29-4 Qt test 4 — bare `HostNumberInput` lowers to a
    /// decimal-safe `TextField { }` with a `DoubleValidator`.
    #[test]
    fn host_number_input_empty_emits_textfield_block() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostNumberInput".to_string(),
                part_name: None,
                props: Vec::new(),
                children: Vec::new(),
            },
        };
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            r.output.contains("TextField {"),
            "expected TextField block, got:\n{}",
            r.output
        );
        assert!(
            r.output.contains("validator: DoubleValidator {"),
            "expected DoubleValidator, got:\n{}",
            r.output
        );
        assert!(
            r.output.contains("import QtQuick.Controls"),
            "expected QtQuick.Controls import, got:\n{}",
            r.output
        );
    }

    fn placeholder_layout(tag: &str, value: LayoutPropValue) -> LayoutDef {
        LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: tag.to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "placeholder".to_string(),
                    value,
                }],
                children: Vec::new(),
            },
        }
    }

    /// EM-14 — a bound `placeholder` is the number field's
    /// `placeholderText`. This read string literals only, so
    /// mosaic-pkg-toolkit's `NumberInput` (`placeholder : slot:
    /// placeholder`) had no placeholder on Qt, with nothing reported. The
    /// literal form is unchanged.
    #[test]
    fn host_number_input_bound_placeholder_is_the_placeholder_text() {
        let m = component(
            "X",
            vec![slot("amount-hint", SlotType::Text, false)],
            vec![],
        );
        for (value, expected) in [
            (
                LayoutPropValue::SlotRef("amount-hint".to_string()),
                "placeholderText: amountHint",
            ),
            (
                LayoutPropValue::Keyword("hint".to_string()),
                "placeholderText: hint",
            ),
            (
                LayoutPropValue::Expr("( hints[0] )".to_string()),
                "placeholderText: ( hints[0] )",
            ),
            (
                LayoutPropValue::String("Amount".to_string()),
                "placeholderText: \"Amount\"",
            ),
        ] {
            let out = from_pipeline(
                &m,
                &placeholder_layout("HostNumberInput", value),
                &empty_style("X"),
            )
            .unwrap()
            .output;
            assert!(out.contains(expected), "expected `{expected}` in:\n{out}");
        }
    }

    /// EM-14 — the shared placeholder lowering treats a bare name as what
    /// the layout compiler means by it, a `For` binding, on every text
    /// field. It used to quote it, so `placeholder : hint` inside
    /// `For ( as: hint )` showed the word "hint" on Qt alone.
    #[test]
    fn host_input_placeholder_binding_is_not_quoted() {
        let m = component("X", vec![], vec![]);
        for tag in ["HostInput", "Input", "HostNumberInput"] {
            let out = from_pipeline(
                &m,
                &placeholder_layout(tag, LayoutPropValue::Keyword("hint".to_string())),
                &empty_style("X"),
            )
            .unwrap()
            .output;
            assert!(out.contains("placeholderText: hint"), "{tag}:\n{out}");
            assert!(!out.contains("placeholderText: \"hint\""), "{tag}:\n{out}");
        }
    }

    /// EM-14 — a slot name that is not a QML identifier is an
    /// `UnsafeSlotName` error on every text field. It used to become
    /// `placeholderText: ""`, a silent drop.
    #[test]
    fn placeholder_unsafe_slot_name_is_rejected() {
        let m = component("X", vec![], vec![]);
        for tag in ["HostInput", "Input", "HostNumberInput"] {
            let err = from_pipeline(
                &m,
                &placeholder_layout(tag, LayoutPropValue::SlotRef("x; evil()".to_string())),
                &empty_style("X"),
            )
            .unwrap_err();
            assert!(
                matches!(err, PipelineEmitError::UnsafeSlotName(_)),
                "{tag}: got {err:?}"
            );
        }
    }

    /// UI29-4 Qt test 5 — `min`/`max` numeric literals map to
    /// DoubleValidator bounds, while fractional value literals remain
    /// decimal text.
    #[test]
    fn host_number_input_value_min_max_map_to_decimal_textfield_props() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostNumberInput".to_string(),
                part_name: None,
                props: vec![
                    LayoutProp {
                        name: "value".to_string(),
                        value: LayoutPropValue::Number(2.5),
                    },
                    LayoutProp {
                        name: "min".to_string(),
                        value: LayoutPropValue::Number(0.0),
                    },
                    LayoutProp {
                        name: "max".to_string(),
                        value: LayoutPropValue::Number(10.5),
                    },
                ],
                children: Vec::new(),
            },
        };
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        let out = &r.output;
        assert!(
            out.contains("text: String(2.5)"),
            "expected fractional text value, got:\n{out}"
        );
        assert!(
            out.contains("bottom: 0"),
            "expected validator bottom: 0, got:\n{out}"
        );
        assert!(
            out.contains("top: 10.5"),
            "expected validator top: 10.5, got:\n{out}"
        );
    }

    /// UI29-4 Qt test 6 — `onChange: emit: onSet` wires
    /// `onTextEdited` (user-initiated only) and dispatches the
    /// parsed floating-point value.
    #[test]
    fn host_number_input_on_change_wires_parsed_text_edited_value() {
        let m = component(
            "X",
            vec![],
            vec![emit_decl(
                "onSet",
                vec![EmitParam {
                    name: "value".to_string(),
                    r#type: EmitPayloadType::Number,
                }],
            )],
        );
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostNumberInput".to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "onChange".to_string(),
                    value: LayoutPropValue::EmitRef("onSet".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            r.output.contains("onTextEdited: {"),
            "expected onTextEdited handler, got:\n{}",
            r.output
        );
        assert!(
            r.output.contains("const nextValue = Number(text)"),
            "expected parsed numeric payload, got:\n{}",
            r.output
        );
        assert!(
            r.output
                .contains("if (text.length > 0 && !isNaN(nextValue)) { set(nextValue) }"),
            "expected valid-number dispatch, got:\n{}",
            r.output
        );
    }

    // =================================================================
    // UI35 — native Qt drag/drop

    fn drag_prop(name: &str, value: LayoutPropValue) -> LayoutProp {
        LayoutProp {
            name: name.to_string(),
            value,
        }
    }

    fn drag_family_fixture() -> (MosmodelComponent, LayoutDef) {
        let iface = component(
            "Board",
            vec![
                slot("drag-key", SlotType::Text, true),
                slot("drag-disabled", SlotType::Bool, true),
                slot(
                    "accepted-kinds",
                    SlotType::List(Box::new(ListInnerType::Text)),
                    true,
                ),
            ],
            vec![
                emit_decl(
                    "onDragStart",
                    vec![
                        param("key", EmitPayloadType::Text),
                        param("kind", EmitPayloadType::Text),
                    ],
                ),
                emit_decl(
                    "onDragEnd",
                    vec![
                        param("key", EmitPayloadType::Text),
                        param("kind", EmitPayloadType::Text),
                        param("dropped", EmitPayloadType::Bool),
                    ],
                ),
                emit_decl(
                    "onDragEnter",
                    vec![
                        param("key", EmitPayloadType::Text),
                        param("kind", EmitPayloadType::Text),
                    ],
                ),
                emit_decl(
                    "onDragLeave",
                    vec![
                        param("key", EmitPayloadType::Text),
                        param("kind", EmitPayloadType::Text),
                    ],
                ),
                emit_decl(
                    "onDropHover",
                    vec![
                        param("key", EmitPayloadType::Text),
                        param("kind", EmitPayloadType::Text),
                        param("targetKey", EmitPayloadType::Text),
                        param("position", EmitPayloadType::Text),
                    ],
                ),
                emit_decl(
                    "onDrop",
                    vec![
                        param("key", EmitPayloadType::Text),
                        param("kind", EmitPayloadType::Text),
                        param("targetKey", EmitPayloadType::Text),
                        param("position", EmitPayloadType::Text),
                    ],
                ),
            ],
        );
        let source = LayoutNode {
            tag: "HostDraggable".to_string(),
            part_name: Some("card".to_string()),
            props: vec![
                drag_prop("drag-key", LayoutPropValue::SlotRef("drag-key".to_string())),
                drag_prop("drag-kind", LayoutPropValue::String("task".to_string())),
                drag_prop(
                    "drag-label",
                    LayoutPropValue::String("Write spec".to_string()),
                ),
                drag_prop(
                    "drag-disabled",
                    LayoutPropValue::SlotRef("drag-disabled".to_string()),
                ),
                drag_prop(
                    "onDragStart",
                    LayoutPropValue::EmitRef("onDragStart".to_string()),
                ),
                drag_prop(
                    "onDragEnd",
                    LayoutPropValue::EmitRef("onDragEnd".to_string()),
                ),
            ],
            children: vec![LayoutNode {
                tag: "Text".to_string(),
                part_name: None,
                props: vec![drag_prop(
                    "content",
                    LayoutPropValue::String("Write spec".to_string()),
                )],
                children: vec![],
            }],
        };
        let target = LayoutNode {
            tag: "HostDropTarget".to_string(),
            part_name: Some("lane".to_string()),
            props: vec![
                drag_prop("drop-key", LayoutPropValue::String("done".to_string())),
                drag_prop(
                    "accepts",
                    LayoutPropValue::SlotRef("accepted-kinds".to_string()),
                ),
                drag_prop(
                    "onDragEnter",
                    LayoutPropValue::EmitRef("onDragEnter".to_string()),
                ),
                drag_prop(
                    "onDragLeave",
                    LayoutPropValue::EmitRef("onDragLeave".to_string()),
                ),
                drag_prop(
                    "onDropHover",
                    LayoutPropValue::EmitRef("onDropHover".to_string()),
                ),
                drag_prop("onDrop", LayoutPropValue::EmitRef("onDrop".to_string())),
            ],
            children: vec![LayoutNode {
                tag: "Text".to_string(),
                part_name: None,
                props: vec![drag_prop(
                    "content",
                    LayoutPropValue::String("Done".to_string()),
                )],
                children: vec![],
            }],
        };
        (
            iface,
            LayoutDef {
                component_name: "Board".to_string(),
                root: LayoutNode {
                    tag: "Column".to_string(),
                    part_name: None,
                    props: vec![],
                    children: vec![source, target],
                },
            },
        )
    }

    #[test]
    fn drag_family_emits_native_pointer_touch_keyboard_and_accessibility_contract() {
        let (iface, layout) = drag_family_fixture();
        let out = from_pipeline(&iface, &layout, &empty_style("Board"))
            .expect("emit Qt drag family")
            .output;

        for required in [
            "DragHandler {",
            "Drag.dragType: Drag.Automatic",
            "Drag.mimeData:",
            "DropArea {",
            "Keys.onPressed: function(event)",
            "Qt.Key_Escape",
            "Qt.Key_Space",
            "Qt.Key_Right",
            "LayoutMirroring.enabled ? -1 : 1",
            "Accessible.onPressAction:",
            "Accessible.announce(message, Accessible.Polite)",
            "property var mosaicDragOwner: mosaicDragScope",
            "source.mosaicDragOwner !== mosaicDragScope",
            "Component.onCompleted: mosaicDragScope.registerTarget",
            "Component.onDestruction: mosaicDragScope.unregisterTarget",
        ] {
            assert!(out.contains(required), "missing {required:?} in:\n{out}");
        }
        assert_eq!(out.matches("id: mosaicDragScope").count(), 1);
        assert_eq!(out.matches("id: mosaicDragAnnouncer").count(), 1);
        assert!(out.contains("property bool mosaicDragDisabled: Boolean(mosaicRoot.dragDisabled)"));
        assert!(out.contains("property var mosaicAcceptsKinds: mosaicRoot.acceptedKinds"));
    }

    #[test]
    fn drag_family_constructs_lifecycle_payloads_once_through_accepted_drop() {
        let (iface, layout) = drag_family_fixture();
        let out = from_pipeline(&iface, &layout, &empty_style("Board"))
            .expect("emit Qt drag lifecycle")
            .output;

        for required in [
            "dragStart(mosaicDragKey, mosaicDragKind)",
            "dragEnd(mosaicDragKey, mosaicDragKind, dropped)",
            "dragEnter(source.mosaicDragKey, source.mosaicDragKind)",
            "dragLeave(source.mosaicDragKey, source.mosaicDragKind)",
            "dropHover(source.mosaicDragKey, source.mosaicDragKind, mosaicDropKey, position)",
            "drop(source.mosaicDragKey, source.mosaicDragKind, mosaicDropKey, position)",
            "if (!accept(activeTarget, source, \"into\")) return false",
            "if (mosaicDragScope.accept(mosaicDropTarget1, drop.source, position))",
            "var dropped = acceptedPointer === source",
            "if (target.mosaicDropDisabled) return false",
            "kinds.indexOf(source.mosaicDragKind) >= 0",
        ] {
            assert!(out.contains(required), "missing {required:?} in:\n{out}");
        }
        assert_eq!(
            out.matches(
                "drop(source.mosaicDragKey, source.mosaicDragKind, mosaicDropKey, position)"
            )
            .count(),
            1,
            "onDrop payload must be constructed by exactly one target callback:\n{out}"
        );
    }

    #[test]
    fn drop_target_column_gap_is_numeric_static_and_reported_honestly() {
        let (iface, layout) = drag_family_fixture();
        for (display, direction, gap, supported) in [
            ("\"flex\"", "\"column\"", "9", true),
            ("flex", "column", "0px", true),
            ("grid", "column", "9", false),
            ("flex", "row", "9", false),
            ("flex", "column", "-1", false),
            ("flex", "column", "100%", false),
            ("flex", "column", "NaN", false),
            ("flex", "column", "9; Qt.quit()", false),
        ] {
            let style = style_with_part("Board", "lane", vec![
                ("min-height", "60"), ("display", display),
                ("flex-direction", direction), ("gap", gap)]);
            let out = from_pipeline(&iface, &layout, &style).unwrap().output;
            let content = out.split("id: mosaicDropTarget1Content").nth(1).unwrap()
                .split("DropArea {").next().unwrap();
            assert_eq!(content.contains("spacing:"), supported, "{gap}: {content}");
            let drops = dropped_style_properties(&iface, &layout, &style);
            for name in ["display", "flex-direction", "gap"] {
                assert_eq!(drops.iter().any(|d| d.name == name), !supported, "{gap}: {name}");
            }
        }
    }

    #[test]
    fn drop_target_gap_keeps_state_overrides_and_unpinned_targets_reported() {
        let (iface, mut layout) = drag_family_fixture();
        layout.root.children[1].props.push(drag_prop(
            "state-when-hover", LayoutPropValue::Expr("true".to_string())));
        for overridden in ["display", "flex-direction", "gap"] {
            let mut style = style_with_part("Board", "lane", vec![
                ("min-height", "60"), ("display", "flex"),
                ("flex-direction", "column"), ("gap", "9")]);
            style.parts[0].states.push(mosstyle_compiler::StateStyle {
                slot: None, slot_is_bool: false, state: "hover".to_string(),
                transitions: vec![], props: vec![sp(overridden, "0")],
            });
            let out = from_pipeline(&iface, &layout, &style).unwrap().output;
            let content = out.split("id: mosaicDropTarget1Content").nth(1).unwrap()
                .split("DropArea {").next().unwrap();
            assert!(!content.contains("spacing:"), "{overridden}: {content}");
            assert!(dropped_style_properties(&iface, &layout, &style)
                .iter().any(|d| d.name == overridden));
        }
        let style = style_with_part("Board", "lane", vec![
            ("display", "flex"), ("flex-direction", "column"), ("gap", "9")]);
        let out = from_pipeline(&iface, &layout, &style).unwrap().output;
        let content = out.split("id: mosaicDropTarget1Content").nth(1).unwrap()
            .split("DropArea {").next().unwrap();
        assert!(!content.contains("spacing:"));
    }

    #[test]
    fn drop_target_preserves_static_nonnegative_minimum_height() {
        let (iface, layout) = drag_family_fixture();
        for (value, expected) in [("60", Some("60")), ("0px", Some("0")),
            ("-1", None), ("NaN", None), ("inf", None), ("100%", None),
            ("60; Qt.quit()", None)] {
            let style = style_with_part("Board", "lane", vec![("min-height", value)]);
            let out = from_pipeline(&iface, &layout, &style).unwrap().output;
            let target = out.split("id: mosaicDropTarget1").nth(1).unwrap()
                .split("ColumnLayout {").next().unwrap();
            match expected {
                Some(height) => assert!(target.contains(&format!("Layout.minimumHeight: {height}")), "{value}: {target}"),
                None => assert!(!target.contains("Layout.minimumHeight:"), "{value}: {target}"),
            }
        }
    }

    #[test]
    fn drop_target_skips_state_dependent_minimum_height() {
        let (iface, mut layout) = drag_family_fixture();
        layout.root.children[1].props.push(drag_prop(
            "state-when-hover", LayoutPropValue::Expr("true".to_string())));
        let mut style = style_with_part("Board", "lane", vec![("min-height", "60")]);
        style.parts[0].states.push(mosstyle_compiler::StateStyle {
            slot: None, slot_is_bool: false, state: "hover".to_string(),
            transitions: vec![], props: vec![sp("min-height", "80")],
        });
        let out = from_pipeline(&iface, &layout, &style).unwrap().output;
        let target = out.split("id: mosaicDropTarget1").nth(1).unwrap()
            .split("ColumnLayout {").next().unwrap();
        assert!(!target.contains("Layout.minimumHeight:"), "{target}");
    }

    #[test]
    fn non_drag_component_omits_drag_controller() {
        let out = from_pipeline(
            &component("Plain", vec![], vec![]),
            &single_box_layout("Plain"),
            &empty_style("Plain"),
        )
        .unwrap()
        .output;
        assert!(!out.contains("mosaicDragScope"));
        assert!(!out.contains("Accessible.announce"));
    }

    // UI32-K-qt — `--emit-project` Qt6 + CMake shell tests
    //
    // Covers UI32 spec §3.1-§3.8 per-PR gates:
    //   §3.4 Composable     : default options = no project shell.
    //   §3.5 Banner          : every emitted file starts with banner.
    //   §3.1 Reproducible    : two runs produce byte-identical output.
    //   §3.6.2 Qt row        : CMake target + qmldir module name shape
    //                          (PascalCase, no hyphen).
    //   §3.6.3 Pinning       : CMakeLists.txt has pinned Qt6 + CMake +
    //                          C++ standard.
    //   §3.7 Output paths    : only the spec §2.2 enumeration.
    //   §3.8 No env reads    : no /Users/, $HOME, etc. in output.
    // =================================================================

    /// Small helper for the UI32 tests: build a minimal HostScroll-
    /// rooted layout (Qt's bare primitive set requires a root that
    /// the emitter knows; Box is fine).
    fn ui32_simple_layout(name: &str) -> LayoutDef {
        LayoutDef {
            component_name: name.to_string(),
            root: LayoutNode {
                tag: "Box".to_string(),
                part_name: None,
                props: Vec::new(),
                children: Vec::new(),
            },
        }
    }

    #[test]
    fn ui32_emit_project_false_is_backward_compatible_with_from_pipeline() {
        let m = component("X", vec![], vec![]);
        let l = ui32_simple_layout("X");
        let s = empty_style("X");

        let legacy = from_pipeline(&m, &l, &s).unwrap();
        let extended = from_pipeline_with_options(&m, &l, &s, &EmitOptions::default()).unwrap();

        assert_eq!(legacy.output, extended.output, ".qml bytes diverged");
        assert_eq!(legacy.component_name, extended.component_name);
        assert!(
            extended.project.is_none(),
            "default options must NOT emit a project shell"
        );
    }

    #[test]
    fn ui32_emit_project_true_returns_project_files() {
        let m = component("Hello", vec![], vec![]);
        let l = ui32_simple_layout("Hello");
        let s = empty_style("Hello");
        let opts = EmitOptions {
            emit_project: true,
            ..Default::default()
        };
        let r = from_pipeline_with_options(&m, &l, &s, &opts).unwrap();
        assert!(
            r.project.is_some(),
            "emit_project: true must produce a shell"
        );
    }

    #[test]
    fn ui32_every_emitted_side_file_carries_auto_generated_banner() {
        let m = component("Hello", vec![], vec![]);
        let l = ui32_simple_layout("Hello");
        let s = empty_style("Hello");
        let opts = EmitOptions {
            emit_project: true,
            ..Default::default()
        };
        let proj = from_pipeline_with_options(&m, &l, &s, &opts)
            .unwrap()
            .project
            .expect("project shell expected");

        // CMakeLists.txt uses `#` for comments.
        assert!(
            proj.cmake_lists.starts_with("# AUTO-GENERATED"),
            "CMakeLists.txt must START with `# AUTO-GENERATED`"
        );
        // main.cpp uses `//` for comments.
        assert!(
            proj.main_cpp.starts_with("// AUTO-GENERATED"),
            "main.cpp must START with `// AUTO-GENERATED`"
        );
        // qmldir uses `#` for comments.
        assert!(
            proj.qmldir.starts_with("# AUTO-GENERATED"),
            "qmldir must START with `# AUTO-GENERATED`"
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
        let l = ui32_simple_layout("Deterministic");
        let s = empty_style("Deterministic");
        let opts = EmitOptions {
            emit_project: true,
            ..Default::default()
        };

        let a = from_pipeline_with_options(&m, &l, &s, &opts).unwrap();
        let b = from_pipeline_with_options(&m, &l, &s, &opts).unwrap();
        assert_eq!(a.output, b.output, ".qml is not deterministic");
        assert_eq!(a.project, b.project, "project shell is not deterministic");
    }

    /// §3.6.2 Qt row: the QML module URI is `Mosaic.<Component>`,
    /// and the CMake target uses the bare component name. Both
    /// flow from the upstream-validated ASCII identifier shape.
    #[test]
    fn ui32_qmldir_and_cmake_use_pascal_component_name() {
        let m = component("ProfileCard", vec![], vec![]);
        let l = ui32_simple_layout("ProfileCard");
        let s = empty_style("ProfileCard");
        let opts = EmitOptions {
            emit_project: true,
            ..Default::default()
        };
        let proj = from_pipeline_with_options(&m, &l, &s, &opts)
            .unwrap()
            .project
            .unwrap();
        // qmldir carries the module URI + the component export.
        assert!(
            proj.qmldir.contains("module Mosaic.ProfileCard"),
            "qmldir must declare module `Mosaic.ProfileCard`, got:\n{}",
            proj.qmldir
        );
        assert!(
            proj.qmldir.contains("ProfileCard 1.0 ProfileCard.qml"),
            "qmldir must export ProfileCard at version 1.0, got:\n{}",
            proj.qmldir
        );
        // CMake target uses the component name (no hyphen — the
        // upstream validator excludes them, which keeps CMake happy).
        assert!(
            proj.cmake_lists.contains("project(ProfileCard"),
            "CMakeLists.txt must declare `project(ProfileCard ...)`"
        );
        assert!(
            proj.cmake_lists.contains("qt_add_executable(ProfileCard"),
            "CMakeLists.txt must add executable `ProfileCard`"
        );
    }

    /// §3.6.3 Pinning. CMakeLists.txt carries the default pinned
    /// Qt + CMake + C++ versions.
    #[test]
    fn ui32_cmake_lists_carries_pinned_default_versions_exactly() {
        let m = component("X", vec![], vec![]);
        let l = ui32_simple_layout("X");
        let s = empty_style("X");
        let opts = EmitOptions {
            emit_project: true,
            ..Default::default()
        };
        let proj = from_pipeline_with_options(&m, &l, &s, &opts)
            .unwrap()
            .project
            .unwrap();
        assert!(
            proj.cmake_lists
                .contains("cmake_minimum_required(VERSION 3.21)"),
            "expected CMake minimum 3.21"
        );
        assert!(
            proj.cmake_lists.contains("find_package(Qt6 6.8 REQUIRED"),
            "expected Qt6 6.8 pin"
        );
        assert!(
            proj.cmake_lists.contains("set(CMAKE_CXX_STANDARD 17)"),
            "expected C++17 standard"
        );
    }

    /// §3.7 Output paths tripwire.
    #[test]
    fn ui32_project_files_struct_exposes_only_spec_22_qt_files() {
        let m = component("X", vec![], vec![]);
        let l = ui32_simple_layout("X");
        let s = empty_style("X");
        let opts = EmitOptions {
            emit_project: true,
            ..Default::default()
        };
        let proj = from_pipeline_with_options(&m, &l, &s, &opts)
            .unwrap()
            .project
            .unwrap();
        let ProjectFiles {
            cmake_lists,
            main_cpp,
            qmldir,
            readme,
        } = proj;
        assert!(!cmake_lists.is_empty(), "CMakeLists.txt empty");
        assert!(!main_cpp.is_empty(), "main.cpp empty");
        assert!(!qmldir.is_empty(), "qmldir empty");
        assert!(!readme.is_empty(), "README.md empty");
    }

    #[test]
    fn ui32_emitted_files_contain_no_environment_specific_strings() {
        let m = component("X", vec![], vec![]);
        let l = ui32_simple_layout("X");
        let s = empty_style("X");
        let opts = EmitOptions {
            emit_project: true,
            ..Default::default()
        };
        let proj = from_pipeline_with_options(&m, &l, &s, &opts)
            .unwrap()
            .project
            .unwrap();
        let all = format!(
            "{}\n{}\n{}\n{}",
            proj.cmake_lists, proj.main_cpp, proj.qmldir, proj.readme
        );
        for banned in ["/Users/", "/home/", "C:\\Users\\", "$HOME"] {
            assert!(
                !all.contains(banned),
                "emitted shell contains environment-specific fragment `{banned}`"
            );
        }
    }

    /// main.cpp loads the component from the embedded QML module via
    /// `qrc:/qt/qml/Mosaic/<Component>/<Component>.qml`. This is the
    /// path `qt_add_qml_module` exposes when given URI `Mosaic.<X>`.
    #[test]
    fn ui32_main_cpp_loads_component_from_embedded_qml_module() {
        let m = component("MyWidget", vec![], vec![]);
        let l = ui32_simple_layout("MyWidget");
        let s = empty_style("MyWidget");
        let opts = EmitOptions {
            emit_project: true,
            ..Default::default()
        };
        let proj = from_pipeline_with_options(&m, &l, &s, &opts)
            .unwrap()
            .project
            .unwrap();
        // The qrc path uses slashes (not dots) to navigate the
        // embedded resource tree.
        assert!(
            proj.main_cpp
                .contains("qrc:/qt/qml/Mosaic/MyWidget/MyWidget.qml"),
            "main.cpp must reference qrc:/qt/qml/Mosaic/MyWidget/MyWidget.qml, got:\n{}",
            proj.main_cpp
        );
        // Must use QApplication + QQuickView so the generated Item is hosted
        // in a visible desktop window while optional host adapters can use
        // QtWidgets file dialogs.
        assert!(
            proj.main_cpp.contains("QApplication"),
            "main.cpp must use QApplication"
        );
        assert!(
            proj.main_cpp.contains("QQuickView"),
            "main.cpp must use QQuickView"
        );
        assert!(
            proj.main_cpp.contains("#include <QQuickItem>"),
            "main.cpp must include QQuickItem so rootObject() converts to QObject*"
        );
        assert!(
            proj.main_cpp
                .contains("view.setResizeMode(QQuickView::SizeRootObjectToView);"),
            "main.cpp must size the generated Item to the view"
        );
        assert!(
            proj.main_cpp.contains("view.show();"),
            "main.cpp must show the generated desktop window"
        );
        let style_setup = proj
            .main_cpp
            .find("QQuickStyle::setStyle(QStringLiteral(\"Basic\"));")
            .expect("main.cpp must choose a customization-capable default Controls style");
        let app_setup = proj
            .main_cpp
            .find("QApplication app(argc, argv);")
            .expect("main.cpp must construct QApplication");
        let offscreen_font_setup = proj
            .main_cpp
            .find("fallbackFont.setStyleHint(QFont::SansSerif);")
            .expect("main.cpp must resolve Qt's offscreen generic font by style hint");
        let view_setup = proj
            .main_cpp
            .find("QQuickView view;")
            .expect("main.cpp must construct the generated view");
        assert!(
            style_setup < app_setup,
            "Controls style must be selected before QApplication/QML initialization"
        );
        assert!(
            app_setup < offscreen_font_setup && offscreen_font_setup < view_setup,
            "offscreen font fallback must run after QApplication and before QML initialization"
        );
        for fragment in [
            "QGuiApplication::platformName() == QStringLiteral(\"offscreen\")",
            "app.font().family() == QStringLiteral(\"Sans Serif\")",
            "fallbackFont.setFamilies({});",
            "fallbackFont.setStyleHint(QFont::SansSerif);",
            "app.setFont(fallbackFont);",
        ] {
            assert!(
                proj.main_cpp.contains(fragment),
                "generated shell omits policy-preserving offscreen font fallback {fragment}"
            );
        }
        assert!(
            !proj.main_cpp.contains("Helvetica") && !proj.main_cpp.contains(".AppleSystemUIFont"),
            "generated shell must not bake in a platform font family"
        );
        assert!(
            proj.main_cpp
                .contains("qEnvironmentVariableIsEmpty(\"QT_QUICK_CONTROLS_STYLE\")"),
            "an explicit host Controls style must override Mosaic's default"
        );
    }

    #[test]
    fn qml_root_exposes_optional_mosaic_host_bridge() {
        let m = component(
            "Review",
            vec![slot("app-title", SlotType::Text, true)],
            vec![EmitDecl {
                name: "onReveal".to_string(),
                params: vec![],
            }],
        );
        let l = ui32_simple_layout("Review");
        let s = empty_style("Review");

        let out = from_pipeline(&m, &l, &s).unwrap().output;

        assert!(
            out.contains("id: mosaicRoot"),
            "root needs a stable id for dynamic prop writes:\n{out}"
        );
        assert!(
            out.contains("property var mosaicHost: null"),
            "root should accept an optional C++ host object:\n{out}"
        );
        assert!(
            out.contains("property var lastHostIntent: null"),
            "root should retain the last structured host intent:\n{out}"
        );
        assert!(
            out.contains("function applyMosaicProps(props)"),
            "root should expose an app-agnostic prop hydrator:\n{out}"
        );
        assert!(
            out.contains("function applyMosaicResponse(response)"),
            "root should normalize host responses that include props and hostIntent:\n{out}"
        );
        assert!(
            out.contains("lastHostIntent = response.hostIntent;"),
            "root should store host intents separately from props:\n{out}"
        );
        assert!(
            out.contains("mosaicRoot[key] = props[key];"),
            "prop hydrator should assign dynamic QML properties:\n{out}"
        );
        assert!(
            out.contains(
                "onMosaicEvent: function(event) { applyMosaicResponse(mosaicHost ? mosaicHost.handleEvent(event) : null) }"
            ),
            "mosaicEvent should round-trip through the optional host:\n{out}"
        );
    }

    #[test]
    fn ui32_project_shell_exposes_optional_mosaic_host_bridge() {
        let m = component("Review", vec![], vec![]);
        let l = ui32_simple_layout("Review");
        let s = empty_style("Review");
        let opts = EmitOptions {
            emit_project: true,
            ..Default::default()
        };
        let proj = from_pipeline_with_options(&m, &l, &s, &opts)
            .unwrap()
            .project
            .unwrap();

        assert!(
            proj.main_cpp
                .contains("#if __has_include(\"MosaicHost.h\")"),
            "main.cpp should compile with or without a host adapter:\n{}",
            proj.main_cpp
        );
        assert!(
            proj.main_cpp.contains("#include <QApplication>"),
            "main.cpp should use QApplication so host adapters can use QtWidgets dialogs:\n{}",
            proj.main_cpp
        );
        assert!(
            proj.main_cpp.contains("QApplication app(argc, argv);"),
            "main.cpp should initialize QApplication for QtWidgets-capable hosts:\n{}",
            proj.main_cpp
        );
        assert!(
            proj.main_cpp.contains("MosaicHost mosaicHost;"),
            "main.cpp should instantiate the optional host:\n{}",
            proj.main_cpp
        );
        assert!(
            proj.main_cpp.contains("MosaicHost::registerTypes();")
                && proj.main_cpp.contains("mosaicHost.attach(root);"),
            "main.cpp should register and attach native host surfaces:\n{}",
            proj.main_cpp
        );
        assert!(
            proj.main_cpp.contains("root->setProperty(\"mosaicHost\""),
            "main.cpp should expose the optional host to QML:\n{}",
            proj.main_cpp
        );
        assert!(
            proj.main_cpp
                .contains("QMetaObject::invokeMethod(root, \"applyMosaicResponse\""),
            "main.cpp should hydrate initial props through QML:\n{}",
            proj.main_cpp
        );
        assert!(
            proj.cmake_lists
                .contains("target_sources(Review PRIVATE MosaicHost.cpp MosaicHost.h)"),
            "CMake should compile an installed host adapter when present:\n{}",
            proj.cmake_lists
        );
        assert!(
            proj.cmake_lists.contains(
                "find_package(Qt6 6.8 REQUIRED COMPONENTS Quick QuickControls2 QmlImportScanner Widgets)"
            ),
            "CMake should resolve QuickControls2 plus QtWidgets host support:\n{}",
            proj.cmake_lists
        );
        assert!(
            proj.cmake_lists.contains(
                "target_link_libraries(Review PRIVATE Qt6::Quick Qt6::QuickControls2 Qt6::Widgets)"
            ),
            "CMake should link the Controls style and native file picker modules:\n{}",
            proj.cmake_lists
        );
        assert!(
            proj.cmake_lists.contains("venture_browser_qt.dll")
                && proj.cmake_lists.contains("libventure_browser_qt.dylib")
                && proj.cmake_lists.contains("libventure_browser_qt.so"),
            "CMake should copy an installed native host library when present:\n{}",
            proj.cmake_lists
        );
    }

    #[test]
    fn native_complete_project_requires_runtime_before_qml_construction() {
        let m = component(
            "Review",
            vec![slot("app-title", SlotType::Text, true)],
            vec![EmitDecl {
                name: "onReveal".to_string(),
                params: vec![],
            }],
        );
        let l = ui32_simple_layout("Review");
        let s = empty_style("Review");
        let opts = EmitOptions {
            emit_project: true,
            require_runtime: true,
            ..Default::default()
        };
        let result = from_pipeline_with_options(&m, &l, &s, &opts).unwrap();
        let project = result.project.unwrap();

        assert!(result.output.contains("required property var mosaicHost"));
        assert!(result
            .output
            .contains("applyMosaicResponse(mosaicHost.handleRequiredEvent(event))"));
        assert!(!result.output.contains("mosaicHost ?"));
        assert!(project.main_cpp.contains("#include \"MosaicHost.h\""));
        assert!(!project.main_cpp.contains("__has_include"));
        assert!(project.main_cpp.contains("mosaicHost.requireRuntime();"));
        let app_setup = project
            .main_cpp
            .find("QApplication app(argc, argv);")
            .unwrap();
        let offscreen_font_setup = project
            .main_cpp
            .find("fallbackFont.setStyleHint(QFont::SansSerif);")
            .expect("runtime-required shell must resolve Qt's offscreen generic font");
        let runtime_setup = project.main_cpp.find("MosaicHost::registerTypes();").unwrap();
        assert!(app_setup < offscreen_font_setup && offscreen_font_setup < runtime_setup);
        assert!(project
            .main_cpp
            .contains("{QStringLiteral(\"app-title\"), QStringLiteral(\"appTitle\")}"));
        assert!(project.main_cpp.contains("QStringLiteral(\"app-title\")"));
        let initial = project
            .main_cpp
            .find("view.setInitialProperties(initialProperties);")
            .unwrap();
        let source = project.main_cpp.find("view.setSource(url);").unwrap();
        assert!(initial < source);
        assert!(project
            .cmake_lists
            .contains("target_sources(Review PRIVATE MosaicHost.cpp MosaicHost.h)"));
        assert!(!project
            .cmake_lists
            .contains("if(EXISTS \"${CMAKE_CURRENT_SOURCE_DIR}/MosaicHost.cpp\")"));
        assert!(project.readme.contains("Native-complete runtime contract"));
    }

    // =================================================================
    // mosstyle inlining — styled `Box [cell]` → `Rectangle`
    //
    // These cover the UI28 §4.5 work that landed the cell-styling that
    // turns the VisiCalc-qt grid from a collapsed black smudge into a
    // real spreadsheet (borders, fixed widths, alignment, state colours).
    // =================================================================

    use mosstyle_compiler::{PartStyle, StateStyle, StyleProp};

    /// UI79 — each authored edge draws on its own side and nowhere else.
    ///
    /// QML's `Rectangle.border` is all-four-edges, so an emitter that fell
    /// back to it for one authored edge would satisfy every positive
    /// assertion. The per-edge count is the half with teeth.
    #[test]
    fn ui79_each_authored_edge_becomes_one_anchored_strip() {
        let strips = |props: Vec<(&str, &str)>| {
            let owned: Vec<StyleProp> = props
                .iter()
                .map(|(n, v)| sp(n, v))
                .collect();
            qml_per_edge_border_lines(&owned, "")
        };

        // The control: no authored edge draws no strip at all.
        assert!(
            strips(vec![("border-width", "1px"), ("border-color", "#243146")]).is_empty(),
            "the all-four shorthand must not become strips"
        );
        assert!(strips(vec![("padding", "8px")]).is_empty());
        // A colour with no width draws nothing — there is no extent.
        assert!(strips(vec![("border-bottom-color", "#243146")]).is_empty());

        let cases = [
            ("top", "height: 2", "anchors.top: parent.top", "anchors.left: parent.left"),
            ("bottom", "height: 2", "anchors.bottom: parent.bottom", "anchors.right: parent.right"),
            ("left", "width: 2", "anchors.left: parent.left", "anchors.top: parent.top"),
            ("right", "width: 2", "anchors.right: parent.right", "anchors.bottom: parent.bottom"),
        ];
        for (edge, extent, pin, span) in cases {
            let out = strips(vec![(&format!("border-{edge}-width"), "2px")]).join("\n");
            assert!(out.contains(extent), "{edge} extent — got:\n{out}");
            assert!(out.contains(pin), "{edge} pin — got:\n{out}");
            assert!(out.contains(span), "{edge} span — got:\n{out}");
            assert_eq!(
                out.matches("Rectangle {").count(),
                1,
                "{edge} must draw ONE strip, not four — got:\n{out}"
            );
        }

        // All four together, so the single-strip assertion above is not
        // passing merely because the emitter can only produce one.
        let all = strips(vec![
            ("border-top-width", "1px"),
            ("border-right-width", "2px"),
            ("border-bottom-width", "3px"),
            ("border-left-width", "4px"),
        ])
        .join("\n");
        assert_eq!(all.matches("Rectangle {").count(), 4, "got:\n{all}");

        // An unauthored edge colour falls back to the shorthand (CSS cascade).
        let inherited = strips(vec![
            ("border-color", "#243146"),
            ("border-bottom-width", "1px"),
        ])
        .join("\n");
        assert!(inherited.contains("#243146"), "got:\n{inherited}");

        // A negative extent is not a border; QML would paint nothing.
        assert!(strips(vec![("border-bottom-width", "-1px")]).is_empty());
    }

    /// UI79 — `border-top-left-radius` is a CORNER, not an edge.
    #[test]
    fn ui79_a_corner_radius_is_not_an_edge() {
        assert!(per_edge_border("border-top-left-radius").is_none());
        assert!(per_edge_border("border-radius").is_none());
        assert!(per_edge_border("border-width").is_none());
        assert!(per_edge_border("border-bottom-style").is_none());
        assert_eq!(per_edge_border("border-bottom-width"), Some((2, "width")));
        assert_eq!(per_edge_border("border-left-color"), Some((3, "color")));
        // The wrapper predicate must fire on a width, not a colour.
        assert!(has_per_edge_border(&[sp("border-bottom-width", "1px")]));
        assert!(!has_per_edge_border(&[sp("border-bottom-color", "#243146")]));
        assert!(!has_per_edge_border(&[sp("border-width", "1px")]));
    }

    #[test]
    fn solid_edge_style_is_consumed_only_with_a_positive_width() {
        let props = vec![
            sp("border-bottom-width", "1px"),
            sp("border-bottom-style", "solid"),
        ];
        assert!(lowered_solid_per_edge_style(&props, "bottom", "1"));
        assert!(!lowered_solid_per_edge_style(&props, "bottom", "0"));
        assert!(!lowered_solid_per_edge_style(&props, "top", "1"));
        let dashed = vec![
            sp("border-bottom-width", "1px"),
            sp("border-bottom-style", "dashed"),
        ];
        assert!(!lowered_solid_per_edge_style(&dashed, "bottom", "1"));
    }

    #[test]
    fn none_edge_style_suppresses_only_the_matching_override() {
        let props = vec![
            sp("border-left-width", "3px"),
            sp("border-left-color", "#cf4b34"),
            sp("border-left-style", "none"),
        ];
        assert!(lowered_hidden_per_edge_style(&props, "left", "3"));
        assert!(qml_per_edge_border_lines(&props, "").is_empty());
        assert!(!lowered_hidden_per_edge_style(&props, "left", "0"));
        assert!(!lowered_hidden_per_edge_style(&props, "right", "3"));
    }

    fn sp(name: &str, value: &str) -> StyleProp {
        StyleProp {
            name: name.to_string(),
            value: value.to_string(),
        }
    }

    #[test]
    fn degree_rotation_is_centered_and_preserves_ordered_states() {
        let base = vec![sp("transform", "\"rotate(45deg)\"")];
        let first = vec![sp("transform", "rotate(-90deg)")];
        let last = vec![sp("transform", "rotate(180deg)")];
        let layers = vec![
            StateLayer { cond_expr: "first".into(), props: &first },
            StateLayer { cond_expr: "last".into(), props: &last },
        ];
        assert_eq!(qml_rotation_lines(&base, &layers), vec![
            "transformOrigin: Item.Center", "rotation: ( last ) ? 180 : ( first ) ? -90 : 45",
        ]);
        assert_eq!(qml_rotation_lines(&[], &layers)[1],
            "rotation: ( last ) ? 180 : ( first ) ? -90 : 0");
        assert!(qml_rectangle_paint_lines(&base).contains(&"rotation: 45".into()));
        assert!(qml_rectangle_paint_lines_with_states(&base, &layers)
            .contains(&"rotation: ( last ) ? 180 : ( first ) ? -90 : 45".into()));
    }

    #[test]
    fn unsupported_degree_rotations_are_not_lowered() {
        for value in ["rotate(1rad)", "rotate(NaNdeg)", "rotate(infdeg)",
            "rotate(1e999deg)", "rotate(45deg) scale(2)", "translate(2px)",
            "rotate(45deg);evil()", "rotate()"] {
            assert_eq!(qml_rotation_degrees(value), None, "{value}");
            assert!(qml_rotation_lines(&[sp("transform", value)], &[]).is_empty());
        }
    }

    #[test]
    fn degree_rotation_report_matches_emitted_box() {
        let layout = box_layout_with_part("card");
        let model = component("X", vec![], vec![]);
        for (value, supported) in [("rotate(45deg)", true), ("rotate(1rad)", false)] {
            let style = style_with_part("X", "card", vec![
                ("background", "#ffffff"), ("width", "8px"),
                ("height", "8px"), ("transform", value),
            ]);
            let output = from_pipeline(&model, &layout, &style).unwrap().output;
            assert_eq!(output.contains("rotation: 45"), supported, "{output}");
            let drops = dropped_style_properties(&model, &layout, &style);
            assert_eq!(drops.iter().any(|drop| drop.name == "transform"), !supported);
            assert!(output.contains("implicitWidth: 8") && output.contains("implicitHeight: 8"));
        }
    }

    /// #15258: Mosaic's directional `align` centers every direct child on the
    /// matching RowLayout / ColumnLayout cross axis and leaves the drop report.
    #[test]
    fn flex_cross_axis_align_attaches_alignment_to_each_child() {
        for (tag, value, expected) in [
            ("Row", "center-vertical", "Qt.AlignVCenter"),
            ("Column", "center-horizontal", "Qt.AlignHCenter"),
        ] {
            let m = component("X", vec![], vec![]);
            let text = |value: &str| LayoutNode {
                tag: "Text".into(),
                part_name: None,
                props: vec![LayoutProp {
                    name: "content".into(),
                    value: LayoutPropValue::String(value.into()),
                }],
                children: vec![],
            };
            let l = LayoutDef {
                component_name: "X".into(),
                root: LayoutNode {
                    tag: tag.into(),
                    part_name: Some("items".into()),
                    props: vec![],
                    children: vec![text("one"), text("two")],
                },
            };
            let s = StyleDef {
                component_name: "X".into(),
                parts: vec![PartStyle {
                    name: "items".into(),
                    base: vec![sp("align", value)],
                    transitions: vec![],
                    states: vec![],
                }],
            };

            let out = from_pipeline(&m, &l, &s).unwrap().output;
            assert_eq!(
                out.matches(&format!("Layout.alignment: {expected}")).count(),
                2,
                "each direct child must carry the {tag}'s cross-axis alignment:\n{out}"
            );
            assert!(
                dropped_style_properties(&m, &l, &s).is_empty(),
                "implemented {tag} alignment was reported dropped"
            );
        }
    }

    /// #15258: a paired conditional is one logical flex child but lowers to
    /// two sibling Loaders. Both alternatives must retain the parent's
    /// cross-axis alignment when the active branch changes at runtime.
    #[test]
    fn flex_cross_axis_align_attaches_alignment_to_both_conditional_loaders() {
        let m = component("X", vec![], vec![]);
        let text = |value: &str| LayoutNode {
            tag: "Text".into(),
            part_name: None,
            props: vec![LayoutProp {
                name: "content".into(),
                value: LayoutPropValue::String(value.into()),
            }],
            children: vec![],
        };
        let l = LayoutDef {
            component_name: "X".into(),
            root: LayoutNode {
                tag: "Row".into(),
                part_name: Some("items".into()),
                props: vec![],
                children: vec![
                    if_with_slot_when("editing", vec![text("yes")]),
                    else_node(vec![text("no")]),
                ],
            },
        };
        let s = StyleDef {
            component_name: "X".into(),
            parts: vec![PartStyle {
                name: "items".into(),
                base: vec![sp("align", "center-vertical")],
                transitions: vec![],
                states: vec![],
            }],
        };

        let out = from_pipeline(&m, &l, &s).unwrap().output;
        assert_eq!(count_occurrences(&out, "Loader {"), 2, "{out}");
        assert_eq!(
            out.matches("Layout.alignment: Qt.AlignVCenter").count(),
            2,
            "both conditional Loaders must carry the Row's alignment:\n{out}"
        );
    }

    #[test]
    fn unsupported_qt_align_value_remains_a_reported_drop() {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".into(),
            root: LayoutNode {
                tag: "Row".into(),
                part_name: Some("items".into()),
                props: vec![],
                children: vec![LayoutNode {
                    tag: "Text".into(),
                    part_name: None,
                    props: vec![],
                    children: vec![],
                }],
            },
        };
        let s = StyleDef {
            component_name: "X".into(),
            parts: vec![PartStyle {
                name: "items".into(),
                base: vec![sp("align", "space-between")],
                transitions: vec![],
                states: vec![],
            }],
        };

        let out = from_pipeline(&m, &l, &s).unwrap().output;
        assert!(!out.contains("Layout.alignment:"), "got:\n{out}");
        let drops = dropped_style_properties(&m, &l, &s);
        assert_eq!(drops.len(), 1, "got: {drops:?}");
        assert_eq!(drops[0].name, "align");
    }

    /// A `cell` part mirroring `Grid.dark.msl`: border, padding, height,
    /// right text-align, plus `selected` / `editing` state blocks.
    fn cell_style(component: &str) -> StyleDef {
        StyleDef {
            component_name: component.to_string(),
            parts: vec![
                PartStyle {
                    name: "sheet".to_string(),
                    base: vec![
                        sp("background", "#1e1e1e"),
                        sp("color", "#cccccc"),
                        sp("font-family", "monospace"),
                        sp("font-size", "12.5px"),
                    ],
                    transitions: vec![],
                    states: vec![],
                },
                PartStyle {
                    name: "cell".to_string(),
                    base: vec![
                        sp("border-width", "1px"),
                        sp("border-color", "#3f3f46"),
                        sp("padding", "2px"),
                        sp("height", "22px"),
                        sp("text-align", "right"),
                        sp("font-weight", "600"),
                    ],
                    transitions: vec![],
                    states: vec![
                        StateStyle {
                            slot: None,
                            slot_is_bool: false,
                            state: "selected".to_string(),
                            transitions: vec![],
                            props: vec![sp("background", "#264f78"), sp("color", "#ffffff")],
                        },
                        StateStyle {
                            slot: None,
                            slot_is_bool: false,
                            state: "editing".to_string(),
                            transitions: vec![],
                            props: vec![sp("background", "#1f4f3f")],
                        },
                    ],
                },
            ],
        }
    }

    fn lp(name: &str, value: LayoutPropValue) -> LayoutProp {
        LayoutProp {
            name: name.to_string(),
            value,
        }
    }

    /// A `For ( index: c )` whose body is a styled `Box [cell]` containing
    /// a `Text ( content: ( v ) )` — the spreadsheet body-cell shape after
    /// package resolution, wrapped in a `HostTable [sheet]` with a
    /// `HostTableColGroup` so column-width threading discovers
    /// `columnWidths`.
    fn styled_cell_table_layout(component: &str) -> LayoutDef {
        let cell_box = LayoutNode {
            tag: "Box".to_string(),
            part_name: Some("cell".to_string()),
            props: vec![
                lp(
                    "state-when-selected",
                    LayoutPropValue::Expr("( r == selectedRow && c == selectedCol )".to_string()),
                ),
                lp(
                    "state-when-editing",
                    LayoutPropValue::Expr("( r == editRow && c == editCol )".to_string()),
                ),
            ],
            children: vec![LayoutNode {
                tag: "Text".to_string(),
                part_name: None,
                props: vec![lp("content", LayoutPropValue::Expr("( v )".to_string()))],
                children: vec![],
            }],
        };
        let inner_for = LayoutNode {
            tag: "For".to_string(),
            part_name: None,
            props: vec![
                lp("each", LayoutPropValue::Keyword("row".to_string())),
                lp("as", LayoutPropValue::Keyword("v".to_string())),
                lp("index", LayoutPropValue::Keyword("c".to_string())),
            ],
            children: vec![cell_box],
        };
        let data_row = LayoutNode {
            tag: "Row".to_string(),
            part_name: Some("data-row".to_string()),
            props: vec![],
            children: vec![inner_for],
        };
        let outer_for = LayoutNode {
            tag: "For".to_string(),
            part_name: None,
            props: vec![
                lp(
                    "each",
                    LayoutPropValue::SlotRef("viewport-rows".to_string()),
                ),
                lp("as", LayoutPropValue::Keyword("row".to_string())),
                lp("index", LayoutPropValue::Keyword("r".to_string())),
            ],
            children: vec![data_row],
        };
        let body = LayoutNode {
            tag: "HostTableBody".to_string(),
            part_name: None,
            props: vec![],
            children: vec![outer_for],
        };
        // ColGroup whose For-Col carries the column-widths slot.
        let colgroup = LayoutNode {
            tag: "HostTableColGroup".to_string(),
            part_name: None,
            props: vec![],
            children: vec![LayoutNode {
                tag: "For".to_string(),
                part_name: None,
                props: vec![
                    lp(
                        "each",
                        LayoutPropValue::SlotRef("column-widths".to_string()),
                    ),
                    lp("as", LayoutPropValue::Keyword("w".to_string())),
                    lp("index", LayoutPropValue::Keyword("cw".to_string())),
                ],
                children: vec![LayoutNode {
                    tag: "Col".to_string(),
                    part_name: Some("col".to_string()),
                    props: vec![lp("width", LayoutPropValue::Expr("( w )".to_string()))],
                    children: vec![],
                }],
            }],
        };
        LayoutDef {
            component_name: component.to_string(),
            root: LayoutNode {
                tag: "HostTable".to_string(),
                part_name: Some("sheet".to_string()),
                props: vec![],
                children: vec![colgroup, body],
            },
        }
    }

    fn styled_cell_component(name: &str) -> MosmodelComponent {
        component(
            name,
            vec![
                slot(
                    "viewport-rows",
                    SlotType::List(Box::new(ListInnerType::Text)),
                    true,
                ),
                slot(
                    "column-widths",
                    SlotType::List(Box::new(ListInnerType::Number)),
                    true,
                ),
                slot("selected-row", SlotType::Number, true),
                slot("selected-col", SlotType::Number, true),
                slot("edit-row", SlotType::Number, true),
                slot("edit-col", SlotType::Number, true),
            ],
            vec![],
        )
    }

    /// Regression: the component root `Item` must publish a
    /// content-derived implicit size.
    ///
    /// Without it, QML's `Item` reports `0 x 0` to whatever parent the
    /// consumer puts the component in, so every generated component
    /// collapses inside a `RowLayout`/`ColumnLayout`/`GridLayout` —
    /// siblings all land at the same coordinate and paint over each
    /// other. Verified on-screen with `qml.exe`: before the fix a row of
    /// four toolkit `Button`s measured `48x0` with each button `0x0`;
    /// after, `279x32` with four distinct, correctly-sized buttons.
    #[test]
    fn component_root_is_sized_to_its_content() {
        let layout = LayoutDef {
            component_name: "Card".to_string(),
            root: LayoutNode {
                tag: "Column".to_string(),
                part_name: None,
                props: vec![],
                children: vec![LayoutNode {
                    tag: "Text".to_string(),
                    part_name: None,
                    props: vec![lp("content", LayoutPropValue::String("Hi".to_string()))],
                    children: vec![],
                }],
            },
        };
        let out = from_pipeline(
            &component("Card", vec![], vec![]),
            &layout,
            &empty_style("Card"),
        )
        .unwrap()
        .output;

        // The sizing lines must sit on the root, i.e. before the layout
        // tree opens — at one indent level inside `Item {`. A `Column` root
        // is bound to the root `Item` (UI21 §2.2), so the root reads the
        // layout's implicit size rather than `childrenRect`, which would
        // loop through the anchors.
        let root_open = out.find("Item {").expect("root Item");
        let tree_open = out.find("    ColumnLayout {").expect("layout root");
        let width_line = out
            .find("    implicitWidth: mosaicLayoutRoot.implicitWidth")
            .expect("root implicitWidth");
        let height_line = out
            .find("    implicitHeight: mosaicLayoutRoot.implicitHeight")
            .expect("root implicitHeight");
        assert!(
            root_open < width_line && width_line < tree_open,
            "implicitWidth must be a property of the root Item:\n{out}"
        );
        assert!(
            root_open < height_line && height_line < tree_open,
            "implicitHeight must be a property of the root Item:\n{out}"
        );
    }

    /// A slot named `implicit-width` camel-cases to `implicitWidth` and
    /// is emitted as a `property` declaration on the root. QML accepts
    /// that shadowing declaration on its own, but pairing it with our
    /// sizing binding on the same object is a hard load failure
    /// (`Property value set multiple times`, verified on Qt 6.8.1). The
    /// author's slot must therefore win for that dimension — emitting
    /// both would break a component that previously worked.
    #[test]
    fn sizing_binding_yields_to_a_colliding_slot_name() {
        let layout = LayoutDef {
            component_name: "Odd".to_string(),
            root: LayoutNode {
                tag: "Column".to_string(),
                part_name: None,
                props: vec![],
                children: vec![LayoutNode {
                    tag: "Text".to_string(),
                    part_name: None,
                    props: vec![lp("content", LayoutPropValue::String("Hi".to_string()))],
                    children: vec![],
                }],
            },
        };
        let out = from_pipeline(
            &component(
                "Odd",
                vec![slot("implicit-width", SlotType::Number, false)],
                vec![],
            ),
            &layout,
            &empty_style("Odd"),
        )
        .unwrap()
        .output;

        // The root is a `Column`, so the root `Item` reads its layout's
        // implicit size (UI21 §2.2) -- and still yields to the slot.
        assert!(
            !out.contains("implicitWidth: mosaicLayoutRoot"),
            "must not bind a dimension the slot already declares:\n{out}"
        );
        assert!(
            out.contains("property real implicitWidth"),
            "the slot declaration must survive:\n{out}"
        );
        // The uncontested dimension is still sized.
        assert!(
            out.contains("implicitHeight: mosaicLayoutRoot.implicitHeight"),
            "the other dimension must still be content-sized:\n{out}"
        );
    }

    /// Regression: an unstyled `Box` lowers to a bare `Item`, which has
    /// no intrinsic size of its own. A `Box`-rooted component would
    /// therefore still collapse even with the root fix — the root would
    /// faithfully measure a child that measures nothing. Verified
    /// on-screen: `0x0` before, `112.7x16` after.
    #[test]
    fn unstyled_box_container_is_sized_to_its_content() {
        let layout = LayoutDef {
            component_name: "BoxCard".to_string(),
            root: LayoutNode {
                tag: "Box".to_string(),
                part_name: None,
                props: vec![],
                children: vec![LayoutNode {
                    tag: "Text".to_string(),
                    part_name: None,
                    props: vec![lp("content", LayoutPropValue::String("Hi".to_string()))],
                    children: vec![],
                }],
            },
        };
        let out = from_pipeline(
            &component("BoxCard", vec![], vec![]),
            &layout,
            &empty_style("BoxCard"),
        )
        .unwrap()
        .output;

        // Root plus the Box container = two content-sized items.
        assert_eq!(
            out.matches("implicitWidth: childrenRect.x + childrenRect.width")
                .count(),
            2,
            "root and unstyled Box must both be content-sized:\n{out}"
        );
    }

    /// A `Spacer` is a zero-implicit-size flex filler: its whole job is
    /// to absorb leftover space via `Layout.fillWidth`/`fillHeight`.
    /// Content-sizing it would be meaningless, so the childless-`Item`
    /// guard must exclude it.
    #[test]
    fn spacer_is_not_content_sized() {
        let layout = LayoutDef {
            component_name: "Bar".to_string(),
            root: LayoutNode {
                tag: "Row".to_string(),
                part_name: None,
                props: vec![],
                children: vec![LayoutNode {
                    tag: "Spacer".to_string(),
                    part_name: None,
                    props: vec![],
                    children: vec![],
                }],
            },
        };
        let out = from_pipeline(
            &component("Bar", vec![], vec![]),
            &layout,
            &empty_style("Bar"),
        )
        .unwrap()
        .output;

        assert!(
            out.contains("Layout.fillWidth: true"),
            "Spacer should still fill:\n{out}"
        );
        // Nothing is content-sized from `childrenRect`: the Spacer must not
        // be, and the root `Item` reads its bound `Row`'s implicit size
        // instead (UI21 §2.2).
        assert_eq!(
            out.matches("implicitWidth: childrenRect.x + childrenRect.width")
                .count(),
            0,
            "Spacer must not be content-sized:\n{out}"
        );
        assert!(
            out.contains("    implicitWidth: mosaicLayoutRoot.implicitWidth"),
            "{out}"
        );
    }

    /// A `Stack` overlays its children by giving each of them
    /// `anchors.fill: parent`. Content-sizing the `Stack` itself with
    /// `childrenRect` would therefore be a binding loop
    /// (`parent.width` ← `implicitWidth` ← `childrenRect.width` ←
    /// `child.width` ← `parent.width`), so the guard must exclude it.
    #[test]
    fn stack_is_not_content_sized_because_children_anchor_to_it() {
        let layout = LayoutDef {
            component_name: "Overlay".to_string(),
            root: LayoutNode {
                tag: "Stack".to_string(),
                part_name: None,
                props: vec![],
                children: vec![LayoutNode {
                    tag: "Text".to_string(),
                    part_name: None,
                    props: vec![lp("content", LayoutPropValue::String("Hi".to_string()))],
                    children: vec![],
                }],
            },
        };
        let out = from_pipeline(
            &component("Overlay", vec![], vec![]),
            &layout,
            &empty_style("Overlay"),
        )
        .unwrap()
        .output;

        assert!(
            out.contains("anchors.fill: parent"),
            "Stack children must still fill the overlay:\n{out}"
        );
        // Only the root is content-sized; the Stack itself is not.
        assert_eq!(
            out.matches("implicitWidth: childrenRect.x + childrenRect.width")
                .count(),
            1,
            "Stack must not be content-sized (binding loop):\n{out}"
        );
    }

    /// A styled `Box [cell]` lowers to a `Rectangle` carrying border,
    /// background and a `Layout.preferredWidth` driven by the discovered
    /// column-widths slot — not the old bare, sizeless `Item`.
    #[test]
    fn styled_box_cell_lowers_to_rectangle_with_border_and_width() {
        let m = styled_cell_component("Grid");
        let l = styled_cell_table_layout("Grid");
        let s = cell_style("Grid");
        let out = from_pipeline(&m, &l, &s).unwrap().output;

        assert!(
            out.contains("Rectangle {"),
            "cell must be a Rectangle:\n{out}"
        );
        assert!(
            out.contains("border.width: 1"),
            "missing border.width:\n{out}"
        );
        assert!(
            out.contains("border.color: \"#3f3f46\""),
            "missing border.color:\n{out}"
        );
        // Column width threaded from the discovered `columnWidths` slot
        // via the inner For's `c` index.
        assert!(
            out.contains("Layout.preferredWidth: columnWidths[c]"),
            "missing column-width thread:\n{out}"
        );
        // Fixed cell height from the part's `height: 22px`.
        assert!(out.contains("implicitHeight: 22"), "missing height:\n{out}");
    }

    /// The cell `Rectangle`'s `color:` is a nested conditional driven by
    /// the `state-when-*` predicates — editing wins over selected wins
    /// over the inherited sheet background.
    #[test]
    fn styled_box_cell_background_is_state_conditional() {
        let m = styled_cell_component("Grid");
        let l = styled_cell_table_layout("Grid");
        let s = cell_style("Grid");
        let out = from_pipeline(&m, &l, &s).unwrap().output;

        // editing (#1f4f3f) outermost, then selected (#264f78), then the
        // inherited sheet background (#1e1e1e) as the else branch.
        assert!(
            out.contains("color: ( ( r == editRow && c == editCol ) ) ? \"#1f4f3f\""),
            "editing branch missing:\n{out}"
        );
        assert!(
            out.contains("\"#264f78\""),
            "selected colour missing:\n{out}"
        );
        assert!(
            out.contains("\"#1e1e1e\""),
            "inherited sheet background fallback missing:\n{out}"
        );
    }

    /// The inner `Text` fills the cell, right-aligns (the part's
    /// `text-align: right`), and takes a selected-conditional colour plus
    /// the inherited monospace font.
    #[test]
    fn styled_box_cell_inner_text_aligns_and_colours() {
        let m = styled_cell_component("Grid");
        let l = styled_cell_table_layout("Grid");
        let s = cell_style("Grid");
        let out = from_pipeline(&m, &l, &s).unwrap().output;

        assert!(
            out.contains("horizontalAlignment: Text.AlignRight"),
            "inner Text must right-align:\n{out}"
        );
        assert!(
            out.contains("anchors.fill: parent"),
            "inner Text must fill the cell:\n{out}"
        );
        // selected → white, else the inherited sheet text colour.
        assert!(
            out.contains(
                "color: ( ( r == selectedRow && c == selectedCol ) ) ? \"#ffffff\" : \"#cccccc\""
            ),
            "inner Text colour conditional missing:\n{out}"
        );
        assert!(
            out.contains("font.family: \"monospace\""),
            "inherited monospace font missing:\n{out}"
        );
        assert!(
            out.contains("font.pixelSize: 13"),
            "fractional inherited font size must lower to a Qt integer:\n{out}"
        );
        assert!(
            out.contains("font.bold: true"),
            "the Box part's font weight must reach its descendant Text:\n{out}"
        );
    }

    /// A state that changes the BORDER changes the border.
    ///
    /// `background` was conditional on state here and `border-color`,
    /// `border-width` and `border-radius` were not, so they were read from the
    /// base part alone. In the toolkit that meant every Alert and every Toast
    /// rendered `border.color: "#055160"` -- the `info` variant's border --
    /// whatever its `variant`, while the background beside it changed colour
    /// correctly. A `danger` alert wore an `info` border.
    ///
    /// The package gate cannot catch a regression here: its pins are
    /// (backend, property) pairs, and `border-color` has to stay pinned for
    /// the unrelated `Text`-part gap (#15276), so a pin that must exist would
    /// also license this coming back. Hence a direct test at the emitter.
    #[test]
    fn a_state_layer_reaches_the_border_and_not_only_the_background() {
        let model = component(
            "BorderedBox",
            vec![slot(
                "variant",
                SlotType::OneOf(vec!["info".to_string(), "danger".to_string()]),
                true,
            )],
            vec![],
        );
        let layout = LayoutDef {
            component_name: "BorderedBox".to_string(),
            root: LayoutNode {
                tag: "Column".to_string(),
                part_name: Some("shell".to_string()),
                props: vec![],
                children: vec![],
            },
        };
        let style = StyleDef {
            component_name: "BorderedBox".to_string(),
            parts: vec![PartStyle {
                name: "shell".to_string(),
                base: vec![
                    sp("background", "#032830"),
                    sp("border-color", "#055160"),
                    sp("border-width", "1px"),
                    sp("border-radius", "4px"),
                ],
                transitions: vec![],
                states: vec![StateStyle {
                    slot: Some("variant".to_string()),
                    slot_is_bool: false,
                    state: "danger".to_string(),
                    transitions: vec![],
                    props: vec![
                        sp("background", "#2c0b0e"),
                        sp("border-color", "#842029"),
                        sp("border-width", "2px"),
                        sp("border-radius", "8px"),
                    ],
                }],
            }],
        };

        let out = from_pipeline(&model, &layout, &style)
            .expect("emit ok")
            .output;

        for (property, expected) in [
            ("color", "( (variant === \"danger\") ) ? \"#2c0b0e\" : \"#032830\""),
            (
                "border.color",
                "( (variant === \"danger\") ) ? \"#842029\" : \"#055160\"",
            ),
            ("border.width", "( (variant === \"danger\") ) ? 2 : 1"),
            ("radius", "( (variant === \"danger\") ) ? 8 : 4"),
        ] {
            let line = format!("{property}: {expected}");
            assert!(
                out.contains(&line),
                "`{property}` did not follow the state layer -- expected\n  {line}\ngot:\n{out}"
            );
        }

        // The failure this replaced emitted a bare constant. Naming it
        // directly keeps the test honest if the expression format changes.
        assert!(
            !out.contains("border.color: \"#055160\"\n"),
            "border.color is still a base-only constant:\n{out}"
        );
    }

    #[test]
    fn ui49_slot_states_follow_model_order_and_reach_generic_and_host_parts() {
        let model = component(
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
                lp("label", LayoutPropValue::String("Delete".to_string())),
                lp(
                    "state-when-selected",
                    LayoutPropValue::Expr("( selected )".to_string()),
                ),
            ],
            children: vec![],
        };
        let layout = LayoutDef {
            component_name: "VariantButton".to_string(),
            root: LayoutNode {
                tag: "Column".to_string(),
                part_name: Some("shell".to_string()),
                props: vec![],
                children: vec![button.clone()],
            },
        };
        let style = StyleDef {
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
                    // Deliberately reverse the authored style order. UI49
                    // precedence comes from model slots: variant, then size.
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

        let mut map = build_part_style_map(&style);
        populate_slot_state_styles(&mut map, &style, &model.slots);
        let layers = collect_state_layers(&button, "button", &map);
        assert_eq!(layers.len(), 3);
        assert_eq!(layers[0].cond_expr, "(variant === \"danger\")");
        assert_eq!(layers[1].cond_expr, "(size === \"compact\")");
        assert_eq!(layers[2].cond_expr, "( selected )");

        let out = from_pipeline(&model, &layout, &style)
            .expect("emit ok")
            .output;
        assert!(
            out.contains("property string variant: \"\"")
                && out.contains("property string size: \"\""),
            "style-only one-of slots missing:\n{out}"
        );
        assert!(
            out.contains("color: ( (variant === \"danger\") ) ? \"#333333\" : \"#222222\""),
            "generic Column did not receive its slot-owned state:\n{out}"
        );
        assert!(
            out.contains(
                "color: ( ( selected ) ) ? \"#ffffff\" : ( (size === \"compact\") ) ? \"#ffaa00\" : ( (variant === \"danger\") ) ? \"#dc3545\" : \"#111111\""
            ),
            "HostButton state precedence is wrong:\n{out}"
        );
    }

    #[test]
    fn a_stack_size_variant_drives_its_qml_geometry() {
        let model = component(
            "Spinner",
            vec![slot(
                "size",
                SlotType::OneOf(vec!["md".to_string(), "lg".to_string()]),
                true,
            )],
            vec![],
        );
        let layout = LayoutDef {
            component_name: "Spinner".to_string(),
            root: LayoutNode {
                tag: "Stack".to_string(),
                part_name: Some("spinner".to_string()),
                props: vec![],
                children: vec![],
            },
        };
        let style = StyleDef {
            component_name: "Spinner".to_string(),
            parts: vec![PartStyle {
                name: "spinner".to_string(),
                base: vec![sp("width", "24px"), sp("height", "24px")],
                transitions: vec![],
                states: vec![StateStyle {
                    slot: Some("size".to_string()),
                    slot_is_bool: false,
                    state: "lg".to_string(),
                    transitions: vec![],
                    props: vec![sp("width", "32px"), sp("height", "32px")],
                }],
            }],
        };

        let out = from_pipeline(&model, &layout, &style).unwrap().output;
        for expected in [
            "implicitWidth: ( (size === \"lg\") ) ? 32 : 24",
            "Layout.preferredWidth: ( (size === \"lg\") ) ? 32 : 24",
            "implicitHeight: ( (size === \"lg\") ) ? 32 : 24",
            "Layout.preferredHeight: ( (size === \"lg\") ) ? 32 : 24",
        ] {
            assert!(out.contains(expected), "missing {expected:?}:\n{out}");
        }
    }

    #[test]
    fn a_host_control_size_variant_drives_geometry_padding_and_typography() {
        let model = component(
            "SizedButton",
            vec![slot(
                "size",
                SlotType::OneOf(vec!["md".to_string(), "sm".to_string()]),
                true,
            )],
            vec![],
        );
        let layout = LayoutDef {
            component_name: "SizedButton".to_string(),
            root: LayoutNode {
                tag: "HostButton".to_string(),
                part_name: Some("button".to_string()),
                props: vec![lp("label", LayoutPropValue::String("Save".to_string()))],
                children: vec![],
            },
        };
        let style = StyleDef {
            component_name: "SizedButton".to_string(),
            parts: vec![PartStyle {
                name: "button".to_string(),
                base: vec![
                    sp("width", "150px"),
                    sp("height", "40px"),
                    sp("padding", "8px"),
                    sp("font-family", "Inter"),
                    sp("font-size", "14px"),
                ],
                transitions: vec![],
                states: vec![StateStyle {
                    slot: Some("size".to_string()),
                    slot_is_bool: false,
                    state: "sm".to_string(),
                    transitions: vec![],
                    props: vec![
                        sp("width", "120px"),
                        sp("height", "32px"),
                        sp("padding", "4px"),
                        sp("padding-left", "5px"),
                        sp("font-family", "monospace"),
                        sp("font-size", "12px"),
                    ],
                }],
            }],
        };

        let out = from_pipeline(&model, &layout, &style).unwrap().output;
        for expected in [
            "implicitWidth: ( (size === \"sm\") ) ? 120 : 150",
            "Layout.preferredWidth: ( (size === \"sm\") ) ? 120 : 150",
            "implicitHeight: ( (size === \"sm\") ) ? 32 : 40",
            "Layout.preferredHeight: ( (size === \"sm\") ) ? 32 : 40",
            "leftPadding: ( (size === \"sm\") ) ? 5 : 8",
            "rightPadding: ( (size === \"sm\") ) ? 4 : 8",
            "topPadding: ( (size === \"sm\") ) ? 4 : 8",
            "bottomPadding: ( (size === \"sm\") ) ? 4 : 8",
            "font.family: ( (size === \"sm\") ) ? \"monospace\" : \"Inter\"",
            "font.pixelSize: ( (size === \"sm\") ) ? 12 : 14",
        ] {
            assert!(out.contains(expected), "missing {expected:?}:\n{out}");
        }
    }

    #[test]
    fn host_input_static_non_shrinking_width_has_a_floor() {
        let model = component("FixedInput", vec![], vec![]);
        let layout = LayoutDef {
            component_name: "FixedInput".into(),
            root: LayoutNode {
                tag: "HostInput".into(), part_name: Some("input".into()),
                props: vec![lp("placeholder", LayoutPropValue::String("Due date".into()))],
                children: vec![],
            },
        };
        for (width, shrink, expected) in [("150", "0", true), ("150", "1", false), ("100%", "0", false)] {
            let style = StyleDef {
                component_name: "FixedInput".into(),
                parts: vec![PartStyle {
                    name: "input".into(), base: vec![sp("width", width), sp("flex-shrink", shrink)],
                    states: vec![], transitions: vec![],
                }],
            };
            let out = from_pipeline(&model, &layout, &style).unwrap().output;
            assert_eq!(out.contains("Layout.minimumWidth: 150"), expected, "{out}");
        }
    }

    #[test]
    fn host_control_full_width_lowers_but_intrinsic_height_remains_a_drop() {
        for tag in ["Input", "HostInput", "HostButton"] {
            let model = component("FluidControl", vec![], vec![]);
            let layout = LayoutDef {
                component_name: "FluidControl".to_string(),
                root: LayoutNode {
                    tag: tag.to_string(),
                    part_name: Some("control".to_string()),
                    props: if tag == "HostButton" {
                        vec![lp("label", LayoutPropValue::String("Save".to_string()))]
                    } else {
                        vec![]
                    },
                    children: vec![],
                },
            };
            let style = StyleDef {
                component_name: "FluidControl".to_string(),
                parts: vec![PartStyle {
                    name: "control".to_string(),
                    base: vec![
                        sp("width", "100%"),
                        sp("height", "max-content"),
                        sp("padding", "8px"),
                    ],
                    transitions: vec![],
                    states: vec![],
                }],
            };

            let out = from_pipeline(&model, &layout, &style).unwrap().output;
            assert!(out.contains("Layout.fillWidth: true"), "{tag}:\n{out}");
            assert!(!out.contains("implicitWidth: 100"), "{tag}:\n{out}");
            assert!(!out.contains("implicitHeight: max-content"), "{tag}:\n{out}");

            let dropped = dropped_style_properties(&model, &layout, &style);
            let names: HashSet<&str> =
                dropped.iter().map(|drop| drop.name.as_str()).collect();
            assert!(
                !names.contains("width"),
                "{tag} fill width must lower: {dropped:?}"
            );
            assert!(
                names.contains("height"),
                "{tag} must report height: {dropped:?}"
            );
            assert!(
                !names.contains("padding"),
                "{tag} padding must lower: {dropped:?}"
            );
        }
    }

    #[test]
    fn unsupported_host_control_percentage_width_remains_a_reported_drop() {
        let model = component("FluidButton", vec![], vec![]);
        let layout = LayoutDef {
            component_name: "FluidButton".to_string(),
            root: LayoutNode {
                tag: "HostButton".to_string(),
                part_name: Some("button".to_string()),
                props: vec![lp("label", LayoutPropValue::String("Save".to_string()))],
                children: vec![],
            },
        };
        let style = style_with_part("FluidButton", "button", vec![("width", "75%")]);

        let out = from_pipeline(&model, &layout, &style).unwrap().output;
        assert!(!out.contains("Layout.fillWidth: true"), "got:\n{out}");
        assert!(!out.contains("implicitWidth: 75"), "got:\n{out}");

        let dropped = dropped_style_properties(&model, &layout, &style);
        assert_eq!(dropped.len(), 1, "got: {dropped:?}");
        assert_eq!(dropped[0].name, "width");
    }

    #[test]
    fn repeated_state_fill_width_remains_a_static_native_fill() {
        let model = component(
            "ResponsiveInput",
            vec![slot("focused", SlotType::Bool, false)],
            vec![],
        );
        let layout = LayoutDef {
            component_name: "ResponsiveInput".to_string(),
            root: LayoutNode {
                tag: "HostInput".to_string(),
                part_name: Some("input".to_string()),
                props: vec![],
                children: vec![],
            },
        };
        let style = StyleDef {
            component_name: "ResponsiveInput".to_string(),
            parts: vec![PartStyle {
                name: "input".to_string(),
                base: vec![sp("width", "100%")],
                transitions: vec![],
                states: vec![StateStyle {
                    slot: Some("focused".to_string()),
                    slot_is_bool: true,
                    state: "true".to_string(),
                    transitions: vec![],
                    props: vec![sp("width", "100%")],
                }],
            }],
        };

        let out = from_pipeline(&model, &layout, &style).unwrap().output;
        assert!(out.contains("Layout.fillWidth: true"), "got:\n{out}");
        assert!(
            !dropped_style_properties(&model, &layout, &style)
                .iter()
                .any(|drop| drop.name == "width")
        );
    }

    #[test]
    fn mixed_host_control_width_modes_remain_reported() {
        let model = component(
            "ResponsiveButton",
            vec![slot(
                "size",
                SlotType::OneOf(vec!["fluid".to_string(), "fixed".to_string()]),
                true,
            )],
            vec![],
        );
        let layout = LayoutDef {
            component_name: "ResponsiveButton".to_string(),
            root: LayoutNode {
                tag: "HostButton".to_string(),
                part_name: Some("button".to_string()),
                props: vec![lp("label", LayoutPropValue::String("Save".to_string()))],
                children: vec![],
            },
        };
        let style = StyleDef {
            component_name: "ResponsiveButton".to_string(),
            parts: vec![PartStyle {
                name: "button".to_string(),
                base: vec![sp("width", "100%")],
                transitions: vec![],
                states: vec![StateStyle {
                    slot: Some("size".to_string()),
                    slot_is_bool: false,
                    state: "fixed".to_string(),
                    transitions: vec![],
                    props: vec![sp("width", "120px")],
                }],
            }],
        };

        let out = from_pipeline(&model, &layout, &style).unwrap().output;
        assert!(!out.contains("Layout.fillWidth: true"), "got:\n{out}");

        let dropped = dropped_style_properties(&model, &layout, &style);
        assert!(
            dropped.iter().any(|drop| drop.name == "width" && drop.value == "100%"),
            "mixed base fill width must remain visible: {dropped:?}"
        );
    }

    /// The `For` delegate `Item` sizes to its children so the styled cell
    /// `Rectangle` actually drives the row layout (the fix for the
    /// collapsed-grid bug).
    #[test]
    fn delegate_width_floor_accepts_only_static_nonnegative_scalars() {
        for value in ["-1", "NaN", "inf", "100%", "auto", "1; evil()"] {
            assert_eq!(static_delegate_min_width(&[sp("width", value), sp("flex-shrink", "0")], &[]), None);
        }
        for (value, expected) in [("0", "0"), ("260", "260"), ("12.5px", "12.5")] {
            assert_eq!(static_delegate_min_width(&[sp("width", value), sp("flex-shrink", "0")], &[]), Some(expected.into()));
        }
        assert_eq!(static_delegate_min_width(&[], &[]), None);
        assert_eq!(static_delegate_min_width(&[sp("width", "260")], &[]), None);
        assert_eq!(static_delegate_min_width(&[sp("width", "260"), sp("flex-shrink", "1")], &[]), None);
        let state = [sp("width", "300")];
        let layers = [StateLayer { cond_expr: "active".into(), props: &state }];
        assert_eq!(static_delegate_min_width(&[sp("width", "260"), sp("flex-shrink", "0")], &layers), None);
        for property in ["min-width", "max-width", "flex", "flex-basis", "flex-shrink"] {
            let state = [sp(property, "100")];
            let layers = [StateLayer { cond_expr: "active".into(), props: &state }];
            assert_eq!(static_delegate_min_width(&[sp("width", "260"), sp("flex-shrink", "0")], &layers), None);
            if property != "flex-shrink" {
                assert_eq!(static_delegate_min_width(&[sp("width", "260"), sp("flex-shrink", "0"), sp(property, "100")], &[]), None);
            }
        }
    }

    #[test]
    fn ordinary_container_preserves_static_non_shrinking_width() {
        for tag in ["Column", "Row", "Box"] {
            let layout = LayoutDef { component_name: "Rail".into(), root: LayoutNode {
                tag: tag.into(), part_name: Some("rail".into()), props: vec![], children: vec![],
            }};
            let style = StyleDef { component_name: "Rail".into(), parts: vec![PartStyle {
                name: "rail".into(), base: vec![sp("width", "236"), sp("flex-shrink", "0"), sp("background", "#ffffff")],
                transitions: vec![], states: vec![],
            }] };
            let model = styled_cell_component("Rail");
            let out = from_pipeline(&model, &layout, &style).unwrap().output;
            assert!(out.contains("Layout.minimumWidth: 236"), "{tag}: {out}");
            let dropped = dropped_style_properties(&model, &layout, &style);
            assert!(dropped.iter().any(|drop| drop.name == "flex-shrink"));
        }
    }

    #[test]
    fn delegate_width_floor_routes_only_a_single_container() {
        for (tag, count, expected) in [("Column", 1, true), ("Row", 1, true),
            ("Box", 1, true), ("Column", 2, false), ("Text", 1, false)] {
            let child = LayoutNode { tag: tag.into(), part_name: Some("floor".into()),
                props: vec![], children: vec![] };
            let layout = LayoutDef { component_name: "Grid".into(), root: LayoutNode {
                tag: "For".into(), part_name: None, props: vec![], children: vec![child; count],
            }};
            let style = StyleDef { component_name: "Grid".into(), parts: vec![PartStyle {
                name: "floor".into(), base: vec![sp("width", "260"), sp("flex-shrink", "0")],
                transitions: vec![], states: vec![],
            }] };
            let out = from_pipeline(&styled_cell_component("Grid"), &layout, &style).unwrap().output;
            let delegate = out.split_once("implicitHeight: childrenRect.height").unwrap().1;
            let first = delegate.lines().find(|line| !line.trim().is_empty()).unwrap().trim();
            assert_eq!(first == "Layout.minimumWidth: 260", expected, "{tag}/{count}: {out}");
        }
    }

    #[test]
    fn for_delegate_sizes_to_children() {
        let m = styled_cell_component("Grid");
        let l = styled_cell_table_layout("Grid");
        let s = cell_style("Grid");
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        assert!(
            out.contains("implicitWidth: childrenRect.width"),
            "delegate must size to children:\n{out}"
        );
        assert!(
            out.contains("implicitHeight: childrenRect.height"),
            "delegate must size to children:\n{out}"
        );
    }

    /// A header `Box [header-cell]` (centered, gray, no own height) still
    /// becomes a styled `Rectangle` with a centered inner Text.
    #[test]
    fn styled_header_cell_centers_and_greys() {
        let style = StyleDef {
            component_name: "Grid".to_string(),
            parts: vec![PartStyle {
                name: "header-cell".to_string(),
                base: vec![
                    sp("background", "#2d2d30"),
                    sp("color", "#9d9d9d"),
                    sp("text-align", "center"),
                    sp("border-width", "1px"),
                    sp("border-color", "#3f3f46"),
                ],
                transitions: vec![],
                states: vec![],
            }],
        };
        let header_box = LayoutNode {
            tag: "Box".to_string(),
            part_name: Some("header-cell".to_string()),
            props: vec![],
            children: vec![LayoutNode {
                tag: "Text".to_string(),
                part_name: None,
                props: vec![lp("content", LayoutPropValue::Expr("( h )".to_string()))],
                children: vec![],
            }],
        };
        let l = LayoutDef {
            component_name: "Grid".to_string(),
            root: header_box,
        };
        let m = component("Grid", vec![], vec![]);
        let out = from_pipeline(&m, &l, &style).unwrap().output;
        assert!(
            out.contains("Rectangle {"),
            "header must be a Rectangle:\n{out}"
        );
        assert!(
            out.contains("color: \"#2d2d30\""),
            "header bg missing:\n{out}"
        );
        assert!(
            out.contains("horizontalAlignment: Text.AlignHCenter"),
            "header must center text:\n{out}"
        );
        assert!(
            out.contains("color: \"#9d9d9d\""),
            "header text colour missing:\n{out}"
        );
    }

    #[test]
    fn styled_column_gap_and_max_width_lower_to_native_qml_layout_attrs() {
        let style = StyleDef {
            component_name: "Panel".to_string(),
            parts: vec![PartStyle {
                name: "screen".to_string(),
                base: vec![sp("gap", "14"), sp("max-width", "980px")],
                transitions: vec![],
                states: vec![],
            }],
        };
        let layout = LayoutDef {
            component_name: "Panel".to_string(),
            root: LayoutNode {
                tag: "Column".to_string(),
                part_name: Some("screen".to_string()),
                props: vec![],
                children: vec![LayoutNode {
                    tag: "Text".to_string(),
                    part_name: None,
                    props: vec![lp("content", LayoutPropValue::String("Hello".to_string()))],
                    children: vec![],
                }],
            },
        };
        let out = from_pipeline(&component("Panel", vec![], vec![]), &layout, &style)
            .unwrap()
            .output;

        assert!(
            out.contains("ColumnLayout {"),
            "styled column should stay a native layout:\n{out}"
        );
        assert!(
            out.contains("spacing: 14"),
            "gap should lower to QML spacing:\n{out}"
        );
        assert!(
            out.contains("Layout.maximumWidth: 980"),
            "max-width should lower to Layout.maximumWidth:\n{out}"
        );
        assert!(
            !out.contains("max-width"),
            "CSS property name must not leak into QML:\n{out}"
        );
    }

    #[test]
    fn styled_row_with_paint_and_padding_wraps_native_qml_layout() {
        let style = StyleDef {
            component_name: "Header".to_string(),
            parts: vec![PartStyle {
                name: "app-header".to_string(),
                base: vec![
                    sp("background", "#0f172a"),
                    sp("border-color", "#334155"),
                    sp("border-radius", "8"),
                    sp("border-width", "1"),
                    sp("gap", "16"),
                    sp("padding", "12"),
                ],
                transitions: vec![],
                states: vec![],
            }],
        };
        let layout = LayoutDef {
            component_name: "Header".to_string(),
            root: under_box(LayoutNode {
                tag: "Row".to_string(),
                part_name: Some("app-header".to_string()),
                props: vec![],
                children: vec![LayoutNode {
                    tag: "Text".to_string(),
                    part_name: None,
                    props: vec![lp("content", LayoutPropValue::String("Header".to_string()))],
                    children: vec![],
                }],
            }),
        };
        let out = from_pipeline(&component("Header", vec![], vec![]), &layout, &style)
            .unwrap()
            .output;

        assert!(
            out.contains("Rectangle {"),
            "painted row should get a Rectangle wrapper:\n{out}"
        );
        assert!(
            out.contains("color: \"#0f172a\""),
            "missing background:\n{out}"
        );
        assert!(
            out.contains("border.color: \"#334155\""),
            "missing border color:\n{out}"
        );
        assert!(
            out.contains("border.width: 1"),
            "missing border width:\n{out}"
        );
        assert!(out.contains("radius: 8"), "missing radius:\n{out}");
        assert!(
            out.contains("RowLayout {"),
            "missing inner row layout:\n{out}"
        );
        assert!(out.contains("x: 12"), "missing horizontal inset:\n{out}");
        assert!(out.contains("y: 12"), "missing vertical inset:\n{out}");
        assert!(
            out.contains("spacing: 16"),
            "missing native spacing:\n{out}"
        );
    }

    // ── UI41, #12028 item 1: `elevation` -> `MultiEffect` drop shadow ──

    fn box_layout_with_part(part: &str) -> LayoutDef {
        LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "Box".to_string(),
                part_name: Some(part.to_string()),
                props: vec![],
                children: vec![LayoutNode {
                    tag: "Text".to_string(),
                    part_name: None,
                    props: vec![lp("content", LayoutPropValue::String("hi".to_string()))],
                    children: vec![],
                }],
            },
        }
    }

    #[test]
    fn box_with_elevation_raised_emits_multieffect_shadow() {
        let style = StyleDef {
            component_name: "X".to_string(),
            parts: vec![PartStyle {
                name: "task-card".to_string(),
                base: vec![
                    sp(
                        "box-shadow",
                        "0 1px 2px rgba(60,45,25,.05), 0 4px 14px rgba(60,45,25,.05)",
                    ),
                    sp("elevation", "raised"),
                    sp("background", "#ffffff"),
                ],
                transitions: vec![],
                states: vec![],
            }],
        };
        let l = box_layout_with_part("task-card");
        let out = from_pipeline(&component("X", vec![], vec![]), &l, &style)
            .unwrap()
            .output;

        assert!(
            out.contains("import QtQuick.Effects"),
            "missing MultiEffect import:\n{out}"
        );
        assert!(
            out.contains("MultiEffect {"),
            "missing MultiEffect block:\n{out}"
        );
        assert!(
            out.contains("shadowVerticalOffset: 4"),
            "raised tier must use offset 4:\n{out}"
        );
        assert!(
            out.contains("shadowColor: \"#40000000\""),
            "missing raised shadow color:\n{out}"
        );
        // The MultiEffect must reference the Rectangle's own id via
        // `source`/`anchors.fill`.
        let id_line = out
            .lines()
            .find(|l| l.trim_start().starts_with("id: mosaicElevation"))
            .expect("Rectangle must carry a synthesized elevation id");
        let id = id_line.trim().trim_start_matches("id: ");
        assert!(
            out.contains(&format!("source: {id}")),
            "MultiEffect must reference the Rectangle's id:\n{out}"
        );
        // The raw box-shadow CSS value never leaks into the shadow block —
        // `elevation` is the only signal Qt reads.
        assert!(!out.contains("rgba(60,45,25"), "got:\n{out}");

        assert!(
            dropped_style_properties(&component("X", vec![], vec![]), &l, &style).is_empty(),
            "the native elevation output must consume its non-inset CSS companion"
        );
    }

    #[test]
    fn box_with_elevation_overlay_emits_deeper_shadow() {
        let style = StyleDef {
            component_name: "X".to_string(),
            parts: vec![PartStyle {
                name: "toast".to_string(),
                base: vec![sp("elevation", "overlay"), sp("background", "#ffffff")],
                transitions: vec![],
                states: vec![],
            }],
        };
        let l = box_layout_with_part("toast");
        let out = from_pipeline(&component("X", vec![], vec![]), &l, &style)
            .unwrap()
            .output;

        assert!(
            out.contains("shadowVerticalOffset: 16"),
            "overlay tier must use offset 16:\n{out}"
        );
        assert!(
            out.contains("shadowColor: \"#60000000\""),
            "missing overlay shadow color:\n{out}"
        );
        assert!(
            dropped_style_properties(&component("X", vec![], vec![]), &l, &style).is_empty(),
            "supported elevation must not be reported dropped"
        );
    }

    #[test]
    fn unsupported_elevation_value_remains_a_drop() {
        // mosstyle validation rejects this before a production emit. Keeping
        // the reporter honest for a directly constructed StyleDef ensures a
        // future token cannot silently gain false coverage.
        let style = StyleDef {
            component_name: "X".to_string(),
            parts: vec![PartStyle {
                name: "card".to_string(),
                base: vec![
                    sp("box-shadow", "0 8px 20px rgba(0,0,0,.2)"),
                    sp("elevation", "floating"),
                    sp("background", "#ffffff"),
                ],
                transitions: vec![],
                states: vec![],
            }],
        };
        let layout = box_layout_with_part("card");
        let model = component("X", vec![], vec![]);

        let out = from_pipeline(&model, &layout, &style).unwrap().output;
        assert!(!out.contains("MultiEffect {"), "unsupported tier lowered:\n{out}");
        let dropped = dropped_style_properties(&model, &layout, &style);
        assert_eq!(dropped.len(), 2, "got: {dropped:?}");
        assert_eq!(dropped[0].name, "box-shadow");
        assert_eq!(dropped[1].name, "elevation");
        assert!(dropped[1].reason.contains("raised"), "got: {dropped:?}");
    }

    #[test]
    fn box_shadow_without_elevation_emits_no_multieffect() {
        let style = StyleDef {
            component_name: "X".to_string(),
            parts: vec![PartStyle {
                name: "card".to_string(),
                base: vec![
                    sp("box-shadow", "0 1px 2px rgba(0,0,0,.1)"),
                    sp("background", "#ffffff"),
                ],
                transitions: vec![],
                states: vec![],
            }],
        };
        let l = box_layout_with_part("card");
        let out = from_pipeline(&component("X", vec![], vec![]), &l, &style)
            .unwrap()
            .output;

        assert!(!out.contains("MultiEffect"), "got:\n{out}");
        assert!(
            !out.contains("import QtQuick.Effects"),
            "got:\n{out}"
        );
        let dropped = dropped_style_properties(&component("X", vec![], vec![]), &l, &style);
        assert_eq!(dropped.len(), 1, "got: {dropped:?}");
        assert_eq!(dropped[0].name, "box-shadow");
    }

    #[test]
    fn inset_box_shadow_alongside_elevation_still_shadows_from_elevation_only() {
        // The theme-toggle moon-icon `inset` hack is a drawing effect, not a
        // portable depth fallback, so it must remain visible to the reporter
        // even when native elevation is emitted alongside it.
        let style = StyleDef {
            component_name: "X".to_string(),
            parts: vec![PartStyle {
                name: "moon".to_string(),
                base: vec![
                    sp("box-shadow", "5px -5px 0 0 #000 inset"),
                    sp("elevation", "raised"),
                ],
                transitions: vec![],
                states: vec![],
            }],
        };
        let l = box_layout_with_part("moon");
        let out = from_pipeline(&component("X", vec![], vec![]), &l, &style)
            .unwrap()
            .output;

        assert!(out.contains("MultiEffect {"), "got:\n{out}");
        assert!(out.contains("shadowVerticalOffset: 4"), "got:\n{out}");
        let dropped = dropped_style_properties(&component("X", vec![], vec![]), &l, &style);
        assert_eq!(dropped.len(), 1, "got: {dropped:?}");
        assert_eq!(dropped[0].name, "box-shadow");
    }

    /// #12028 item 1's XAML PR found a real gap: `Row`/`Column` never
    /// wired up elevation at all in an early pass. Qt's `Row`/`Column`
    /// share `emit_styled_layout_container_qml` with `Stack`, but that
    /// function has its OWN separate paint-line builder
    /// (`qml_rectangle_paint_lines`) from `Box`'s (`lower_styled_box`) --
    /// this test locks in that the Row path was actually wired, not
    /// assumed to inherit Box's wiring for free.
    #[test]
    fn row_with_elevation_only_forces_wrapper_and_emits_shadow() {
        let style = StyleDef {
            component_name: "Header".to_string(),
            parts: vec![PartStyle {
                name: "toolbar".to_string(),
                base: vec![sp("elevation", "raised")],
                transitions: vec![],
                states: vec![],
            }],
        };
        let layout = LayoutDef {
            component_name: "Header".to_string(),
            root: LayoutNode {
                tag: "Row".to_string(),
                part_name: Some("toolbar".to_string()),
                props: vec![],
                children: vec![LayoutNode {
                    tag: "Text".to_string(),
                    part_name: None,
                    props: vec![lp("content", LayoutPropValue::String("hi".to_string()))],
                    children: vec![],
                }],
            },
        };
        let out = from_pipeline(&component("Header", vec![], vec![]), &layout, &style)
            .unwrap()
            .output;

        assert!(
            out.contains("Rectangle {"),
            "elevation-only Row must still get a Rectangle wrapper:\n{out}"
        );
        assert!(out.contains("MultiEffect {"), "got:\n{out}");
        assert!(out.contains("shadowVerticalOffset: 4"), "got:\n{out}");
    }

    #[test]
    fn layout_container_font_weight_reaches_descendant_text_without_cell_anchors() {
        for (weight, expected) in [("bold", "true"), ("normal", "false")] {
            let style = StyleDef {
                component_name: "StatusPill".to_string(),
                parts: vec![PartStyle {
                    name: "pill".to_string(),
                    base: vec![sp("font-weight", weight)],
                    transitions: vec![],
                    states: vec![],
                }],
            };
            let layout = LayoutDef {
                component_name: "StatusPill".to_string(),
                root: LayoutNode {
                    tag: "Row".to_string(),
                    part_name: Some("pill".to_string()),
                    props: vec![],
                    children: vec![LayoutNode {
                        tag: "Text".to_string(),
                        part_name: None,
                        props: vec![lp(
                            "content",
                            LayoutPropValue::String("Status".to_string()),
                        )],
                        children: vec![],
                    }],
                },
            };
            let model = component("StatusPill", vec![], vec![]);

            let out = from_pipeline(&model, &layout, &style).unwrap().output;
            assert!(
                out.contains(&format!("font.bold: {expected}")),
                "container font weight must reach descendant Text:\n{out}"
            );
            assert!(
                !out.contains("anchors.fill: parent"),
                "ordinary container inheritance must not apply cell geometry:\n{out}"
            );
            assert!(
                dropped_style_properties(&model, &layout, &style).is_empty(),
                "implemented container font weight was reported dropped"
            );
        }
    }

    #[test]
    fn unsupported_layout_container_font_weight_remains_dropped() {
        let style = StyleDef {
            component_name: "StatusPill".to_string(),
            parts: vec![PartStyle {
                name: "pill".to_string(),
                base: vec![sp("font-weight", "semibold")],
                transitions: vec![],
                states: vec![],
            }],
        };
        let layout = LayoutDef {
            component_name: "StatusPill".to_string(),
            root: LayoutNode {
                tag: "Row".to_string(),
                part_name: Some("pill".to_string()),
                props: vec![],
                children: vec![LayoutNode {
                    tag: "Text".to_string(),
                    part_name: None,
                    props: vec![lp("content", LayoutPropValue::String("Status".to_string()))],
                    children: vec![],
                }],
            },
        };
        let model = component("StatusPill", vec![], vec![]);

        let out = from_pipeline(&model, &layout, &style).unwrap().output;
        assert!(
            !out.contains("font.bold:"),
            "got unsupported weight:\n{out}"
        );
        let drops = dropped_style_properties(&model, &layout, &style);
        assert_eq!(drops.len(), 1, "got: {drops:?}");
        assert_eq!(drops[0].name, "font-weight");
    }

    /// `HostButton`'s styled background is a nested `background: Rectangle
    /// { ... }` property VALUE, not a sibling in the object tree -- a
    /// naive port of the Box wiring would try (and fail) to attach a
    /// sibling `MultiEffect` to that nested Rectangle. This locks in that
    /// the shadow instead attaches to the `Button` element itself.
    #[test]
    fn host_button_with_elevation_shadows_the_button_not_its_nested_background() {
        let style = StyleDef {
            component_name: "X".to_string(),
            parts: vec![PartStyle {
                name: "danger".to_string(),
                base: vec![sp("background", "#f87171"), sp("elevation", "raised")],
                transitions: vec![],
                states: vec![],
            }],
        };
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostButton".to_string(),
                part_name: Some("danger".to_string()),
                props: vec![LayoutProp {
                    name: "label".to_string(),
                    value: LayoutPropValue::String("Delete".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let out = from_pipeline(&m, &l, &style).unwrap().output;

        assert!(
            out.contains("background: Rectangle {"),
            "existing nested background styling must be unaffected:\n{out}"
        );
        assert!(out.contains("MultiEffect {"), "got:\n{out}");
        // The MultiEffect must come AFTER the Button's own closing brace,
        // not inside the nested `background: Rectangle { ... }` block.
        let button_close = out.find("}\n").unwrap();
        let multieffect_pos = out.find("MultiEffect {").unwrap();
        let button_open = out.find("Button {").unwrap();
        assert!(
            multieffect_pos > button_open,
            "MultiEffect must appear after Button opens:\n{out}"
        );
        let _ = button_close; // sanity anchor only
    }

    /// `HostDraggable` already allocates a real `id:` for its drag-source
    /// `Item` (needed by the drag machinery itself) -- elevation should
    /// reuse that id rather than allocating a second one.
    #[test]
    fn host_draggable_with_elevation_reuses_existing_drag_source_id() {
        let style = StyleDef {
            component_name: "Board".to_string(),
            parts: vec![PartStyle {
                name: "board-card".to_string(),
                base: vec![sp("elevation", "raised")],
                transitions: vec![],
                states: vec![],
            }],
        };
        let l = LayoutDef {
            component_name: "Board".to_string(),
            root: LayoutNode {
                tag: "HostDraggable".to_string(),
                part_name: Some("board-card".to_string()),
                props: vec![LayoutProp {
                    name: "drag-key".to_string(),
                    value: LayoutPropValue::String("card-1".to_string()),
                }],
                children: vec![LayoutNode {
                    tag: "Text".to_string(),
                    part_name: None,
                    props: vec![lp("content", LayoutPropValue::String("hi".to_string()))],
                    children: vec![],
                }],
            },
        };
        let out = from_pipeline(&component("Board", vec![], vec![]), &l, &style)
            .unwrap()
            .output;

        assert!(out.contains("MultiEffect {"), "got:\n{out}");
        assert!(
            out.contains("source: mosaicDragSource0"),
            "must reuse the drag machinery's existing id, not allocate a new one:\n{out}"
        );
        assert!(
            !out.contains("mosaicElevation0"),
            "must not allocate a redundant elevation id when a drag id already exists:\n{out}"
        );
    }

    /// `HostDraggable` owns its visual box just as a styled `Column` does.
    /// TaskApp's board cards rely on that box for their fill, inset, spacing,
    /// border, overdue edge, radius, pointer cursor, and elevation.
    #[test]
    fn host_draggable_lowers_native_container_styles_and_reconciles_native_shadow() {
        let style = StyleDef {
            component_name: "Board".to_string(),
            parts: vec![PartStyle {
                name: "board-card".to_string(),
                base: vec![
                    sp("background", "#fffdfa"),
                    sp("padding", "11px"),
                    sp("gap", "6px"),
                    sp("border-width", "1px"),
                    sp("border-color", "#e6ded3"),
                    sp("border-left-width", "3px"),
                    sp("border-left-color", "#cf4b34"),
                    sp("border-left-style", "solid"),
                    sp("border-radius", "9px"),
                    sp("box-shadow", "0 1px 2px rgba(60,45,25,.05)"),
                    sp("elevation", "raised"),
                    sp("cursor", "grab"),
                ],
                transitions: vec![],
                states: vec![],
            }],
        };
        let l = LayoutDef {
            component_name: "Board".to_string(),
            root: LayoutNode {
                tag: "HostDraggable".to_string(),
                part_name: Some("board-card".to_string()),
                props: vec![LayoutProp {
                    name: "drag-key".to_string(),
                    value: LayoutPropValue::String("card-1".to_string()),
                }],
                children: vec![LayoutNode {
                    tag: "Text".to_string(),
                    part_name: None,
                    props: vec![lp("content", LayoutPropValue::String("hi".to_string()))],
                    children: vec![],
                }],
            },
        };
        let m = component("Board", vec![], vec![]);
        let out = from_pipeline(&m, &l, &style).unwrap().output;

        for expected in [
            "Rectangle {\n        id: mosaicDragSource0",
            "implicitWidth: mosaicDragSource0Content.implicitWidth + 11 + 11",
            "implicitHeight: mosaicDragSource0Content.implicitHeight + 11 + 11",
            "color: \"#fffdfa\"",
            "radius: 9",
            "border.color: \"#e6ded3\"",
            "border.width: 1",
            "x: 11",
            "y: 11",
            "spacing: 6",
            "color: \"#cf4b34\"",
            "width: 3",
            "anchors.left: parent.left",
            "cursorShape: Qt.OpenHandCursor",
            "source: mosaicDragSource0",
        ] {
            assert!(out.contains(expected), "missing {expected:?} in:\n{out}");
        }

        assert!(
            dropped_style_properties(&m, &l, &style).is_empty(),
            "the supported draggable surface should retire its paired shadow drop"
        );
    }

    /// A draggable is a container, so its inheritable typography belongs on
    /// descendant Text nodes. The common clipping trio is lowered as one unit:
    /// the surface clips while each descendant remains single-line and elides.
    #[test]
    fn host_draggable_inherits_text_style_and_lowers_ellipsis_trio() {
        let style = StyleDef {
            component_name: "Calendar".to_string(),
            parts: vec![PartStyle {
                name: "calendar-event".to_string(),
                base: vec![
                    sp("color", "#b6741a"),
                    sp("font-size", "11"),
                    sp("overflow", "hidden"),
                    sp("white-space", "nowrap"),
                    sp("text-overflow", "ellipsis"),
                ],
                transitions: vec![],
                states: vec![],
            }],
        };
        let layout = LayoutDef {
            component_name: "Calendar".to_string(),
            root: LayoutNode {
                tag: "HostDraggable".to_string(),
                part_name: Some("calendar-event".to_string()),
                props: vec![LayoutProp {
                    name: "drag-key".to_string(),
                    value: LayoutPropValue::String("event-1".to_string()),
                }],
                children: vec![LayoutNode {
                    tag: "Text".to_string(),
                    part_name: None,
                    props: vec![lp(
                        "content",
                        LayoutPropValue::String("A long calendar event".to_string()),
                    )],
                    children: vec![],
                }],
            },
        };
        let component = component("Calendar", vec![], vec![]);
        let out = from_pipeline(&component, &layout, &style).unwrap().output;

        for expected in [
            "clip: true",
            "color: \"#b6741a\"",
            "font.pixelSize: 11",
            "Layout.fillWidth: true",
            "wrapMode: Text.NoWrap",
            "elide: Text.ElideRight",
        ] {
            assert!(out.contains(expected), "missing {expected:?} in:\n{out}");
        }
        assert!(
            dropped_style_properties(&component, &layout, &style).is_empty(),
            "the supported draggable text contract must retire all five drops"
        );
    }

    #[test]
    fn host_draggable_keeps_unsupported_text_style_values_reported() {
        let style = StyleDef {
            component_name: "Calendar".to_string(),
            parts: vec![PartStyle {
                name: "calendar-event".to_string(),
                base: vec![
                    sp("color", "rgba(1, 2, 3, .5)"),
                    sp("font-size", "0"),
                    sp("overflow", "scroll"),
                    sp("white-space", "normal"),
                    sp("text-overflow", "clip"),
                ],
                transitions: vec![],
                states: vec![],
            }],
        };
        let layout = LayoutDef {
            component_name: "Calendar".to_string(),
            root: LayoutNode {
                tag: "HostDraggable".to_string(),
                part_name: Some("calendar-event".to_string()),
                props: vec![LayoutProp {
                    name: "drag-key".to_string(),
                    value: LayoutPropValue::String("event-1".to_string()),
                }],
                children: vec![LayoutNode {
                    tag: "Text".to_string(),
                    part_name: None,
                    props: vec![lp("content", LayoutPropValue::String("Event".to_string()))],
                    children: vec![],
                }],
            },
        };
        let component = component("Calendar", vec![], vec![]);
        let out = from_pipeline(&component, &layout, &style).unwrap().output;

        for unexpected in [
            "rgba(1, 2, 3, .5)",
            "font.pixelSize: 0",
            "clip: true",
            "wrapMode: Text.NoWrap",
            "elide: Text.ElideRight",
        ] {
            assert!(
                !out.contains(unexpected),
                "unsupported value leaked as {unexpected:?} in:\n{out}"
            );
        }
        let names = dropped_style_properties(&component, &layout, &style)
            .into_iter()
            .map(|drop| drop.name)
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            vec![
                "color",
                "font-size",
                "overflow",
                "text-overflow",
                "white-space",
            ]
        );
    }

    #[test]
    fn styled_wrapper_does_not_assign_fixed_dimensions_twice() {
        let style = StyleDef {
            component_name: "Sidebar".to_string(),
            parts: vec![PartStyle {
                name: "sidebar".to_string(),
                base: vec![
                    sp("width", "236px"),
                    sp("height", "480px"),
                    sp("padding", "20px"),
                    sp("background", "#1a1714"),
                ],
                transitions: vec![],
                states: vec![],
            }],
        };
        let layout = LayoutDef {
            component_name: "Sidebar".to_string(),
            root: LayoutNode {
                tag: "Column".to_string(),
                part_name: Some("sidebar".to_string()),
                props: vec![],
                children: vec![LayoutNode {
                    tag: "Text".to_string(),
                    part_name: None,
                    props: vec![lp("content", LayoutPropValue::String("Menu".to_string()))],
                    children: vec![],
                }],
            },
        };
        let out = from_pipeline(&component("Sidebar", vec![], vec![]), &layout, &style)
            .unwrap()
            .output;

        // The component root always carries one `implicitWidth` /
        // `implicitHeight` pair; for this bound `Column` root it reads the
        // wrapper's implicit size (UI21 §2.2). This test is about the
        // *styled wrapper* below it, which must contribute exactly one more —
        // the fixed dimension from the part — and must NOT additionally
        // emit a content-derived one on top of it. So: two `implicitWidth:`
        // lines in total, and none in the `childrenRect` form.
        assert_eq!(
            out.matches("implicitWidth:").count(),
            2,
            "fixed width and content-derived width must not both be emitted \
             on the styled wrapper (root contributes one):\n{out}"
        );
        assert_eq!(
            out.matches("implicitHeight:").count(),
            2,
            "fixed height and content-derived height must not both be emitted \
             on the styled wrapper (root contributes one):\n{out}"
        );
        assert_eq!(
            out.matches("implicitWidth: childrenRect").count(),
            0,
            "nothing should be content-sized from childrenRect here:\n{out}"
        );
        assert_eq!(
            out.matches("implicitHeight: childrenRect").count(),
            0,
            "nothing should be content-sized from childrenRect here:\n{out}"
        );
        assert!(
            out.contains("    implicitWidth: mosaicLayoutRoot.implicitWidth"),
            "{out}"
        );
        assert!(out.contains("implicitWidth: 236"));
        assert!(out.contains("Layout.preferredWidth: 236"));
        assert!(out.contains("implicitHeight: 480"));
        assert!(out.contains("Layout.preferredHeight: 480"));
    }

    #[test]
    fn styled_text_part_lowers_font_and_color_to_qml_text_attrs() {
        let style = StyleDef {
            component_name: "Title".to_string(),
            parts: vec![PartStyle {
                name: "app-title".to_string(),
                base: vec![
                    sp("width", "150"),
                    sp("color", "#f8fafc"),
                    sp("font-size", "28.5"),
                    sp("font-weight", "700"),
                    sp("text-align", "center"),
                ],
                transitions: vec![],
                states: vec![],
            }],
        };
        let layout = LayoutDef {
            component_name: "Title".to_string(),
            root: LayoutNode {
                tag: "Text".to_string(),
                part_name: Some("app-title".to_string()),
                props: vec![lp("content", LayoutPropValue::String("Engram".to_string()))],
                children: vec![],
            },
        };
        let out = from_pipeline(&component("Title", vec![], vec![]), &layout, &style)
            .unwrap()
            .output;

        assert!(out.contains("width: 150"), "missing text width:\n{out}");
        assert!(out.contains("Layout.preferredWidth: 150"));

        assert!(
            out.contains("color: \"#f8fafc\""),
            "missing text color:\n{out}"
        );
        assert!(
            out.contains("font.pixelSize: 29"),
            "missing font size:\n{out}"
        );
        assert!(
            !out.contains("font.pixelSize: 28.5"),
            "Qt's integer pixelSize property must not receive a fraction:\n{out}"
        );
        assert!(
            out.contains("font.bold: true"),
            "missing font weight:\n{out}"
        );
        assert!(
            out.contains("horizontalAlignment: Text.AlignHCenter"),
            "missing text alignment:\n{out}"
        );
        assert_eq!(
            out.matches("Rectangle {").count(),
            0,
            "text-only styling must keep the bare Text shape:\n{out}"
        );
    }

    #[test]
    fn text_width_rejects_invalid_geometry_and_preserves_fill() {
        for value in ["-1", "NaN", "inf", "75%", "auto", "1; evil()", "1.2.3"] {
            assert!(qml_text_width_lines(&[sp("width", value)], &[]).is_empty(), "{value}");
        }
        assert_eq!(qml_text_width_lines(&[sp("width", "100%")], &[]),
            vec!["Layout.fillWidth: true"]);
        assert_eq!(qml_text_width_lines(&[sp("width", "190px")], &[]),
            vec!["width: 190", "Layout.preferredWidth: 190"]);
    }

    #[test]
    fn text_static_non_shrinking_width_has_a_floor() {
        let base = [sp("width", "150"), sp("flex-shrink", "0")];
        assert_eq!(qml_text_width_lines(&base, &[]),
            vec!["width: 150", "Layout.preferredWidth: 150", "Layout.minimumWidth: 150"]);
        for conflict in ["min-width", "max-width", "flex", "flex-basis"] {
            let mut props = base.to_vec();
            props.push(sp(conflict, "1"));
            assert!(!qml_text_width_lines(&props, &[]).iter()
                .any(|line| line.starts_with("Layout.minimumWidth:")));
        }
        for property in ["width", "flex-shrink"] {
            let overrides = [sp(property, "1")];
            let layers = [StateLayer { cond_expr: "active".into(), props: &overrides }];
            assert!(!qml_text_width_lines(&base, &layers).iter()
                .any(|line| line.starts_with("Layout.minimumWidth:")));
        }
    }

    #[test]
    fn text_width_states_are_ordered_and_mixed_geometry_is_not_consumed() {
        let base = [sp("width", "150")];
        let first = [sp("width", "180")];
        let last = [sp("width", "190")];
        let layers = [
            StateLayer { cond_expr: "first".into(), props: &first },
            StateLayer { cond_expr: "last".into(), props: &last },
        ];
        let lines = qml_text_width_lines(&base, &layers);
        assert_eq!(lines[0], "width: ( last ) ? 190 : ( first ) ? 180 : 150");
        let invalid = [sp("width", "100%")];
        assert!(qml_text_width_lines(&base,
            &[StateLayer { cond_expr: "active".into(), props: &invalid }]).is_empty());
    }

    #[test]
    fn styled_text_surface_wraps_paint_and_padding_around_semantic_text() {
        let style = StyleDef {
            component_name: "PanelLabel".to_string(),
            parts: vec![PartStyle {
                name: "label".to_string(),
                base: vec![
                    sp("background", "#252019"),
                    sp("border-color", "#6b5f50"),
                    sp("border-width", "2px"),
                    sp("border-radius", "4px"),
                    sp("padding", "8px"),
                    sp("padding-left", "13px"),
                    sp("padding-bottom", "11px"),
                    sp("color", "#f8fafc"),
                ],
                transitions: vec![],
                states: vec![],
            }],
        };
        let layout = LayoutDef {
            component_name: "PanelLabel".to_string(),
            root: LayoutNode {
                tag: "Text".to_string(),
                part_name: Some("label".to_string()),
                props: vec![
                    lp("content", LayoutPropValue::String("Details".to_string())),
                    lp("a11y-role", LayoutPropValue::Keyword("heading".to_string())),
                ],
                children: vec![],
            },
        };
        let model = component("PanelLabel", vec![], vec![]);
        let out = from_pipeline(&model, &layout, &style).unwrap().output;

        for expected in [
            "Rectangle {",
            "color: \"#252019\"",
            "border.color: \"#6b5f50\"",
            "border.width: 2",
            "radius: 4",
            "implicitWidth: mosaicContent0.implicitWidth + 13 + 8",
            "implicitHeight: mosaicContent0.implicitHeight + 8 + 11",
            "id: mosaicContent0",
            "x: 13",
            "y: 8",
            "Text {",
            "text: \"Details\"",
            "color: \"#f8fafc\"",
            "Accessible.role: Accessible.Heading",
        ] {
            assert!(out.contains(expected), "missing {expected:?}:\n{out}");
        }

        let dropped = dropped_style_properties(&model, &layout, &style);
        assert!(
            dropped.is_empty(),
            "the surface wrapper must consume every authored property: {dropped:?}"
        );
        let mut sized_style = style.clone();
        sized_style.parts[0].base.push(sp("width", "190"));
        let sized = from_pipeline(&model, &layout, &sized_style).unwrap().output;
        assert_eq!(sized.matches("Layout.preferredWidth: 190").count(), 1);
        assert_eq!(sized.matches("implicitWidth: 190").count(), 1);
        assert!(!sized.lines().any(|line| line.trim() == "width: 190"),
            "the inner semantic Text must not claim the outer width: {sized}");
    }

    /// An unstyled `Box` (no matching part) keeps the bare `Item` shape —
    /// the styled path must not perturb styleless emission.
    #[test]
    fn unstyled_box_still_lowers_to_item() {
        let m = component("Plain", vec![], vec![]);
        let l = single_box_layout("Plain");
        // Style declares a `cell` part, but the Box has no part_name, so
        // the styled path must not trigger.
        let s = cell_style("Plain");
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        // The root wrapper Item plus the Box's own Item — no Rectangle.
        assert!(
            !out.contains("Rectangle {"),
            "unstyled Box must not become a Rectangle:\n{out}"
        );
        assert!(
            out.matches("Item {").count() >= 2,
            "Box must stay an Item:\n{out}"
        );
    }

    /// `qml_hex_color_or_none` only accepts `#RGB` / `#RRGGBB` (the
    /// security gate against attacker-controlled colour tokens reaching a
    /// QML string position).
    #[test]
    fn hex_color_gate_rejects_non_hex() {
        assert_eq!(qml_hex_color_or_none("#abc").as_deref(), Some("#aabbcc"));
        assert_eq!(qml_hex_color_or_none("#1E1E1E").as_deref(), Some("#1e1e1e"));
        assert!(qml_hex_color_or_none("red").is_none());
        assert!(qml_hex_color_or_none("rgba(0,0,0,1)").is_none());
        assert!(qml_hex_color_or_none("#12").is_none());
        assert!(qml_hex_color_or_none("#ggg").is_none());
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
        // r#"disabled === "disabled""# is what the enum shape would emit for a bool slot. It is
        // always false, which is the silent no-op UI57 fixes (#14639).
        assert!(!out.contains(r#"disabled === "disabled""#), "got:\n{out}");
        // The enum axis in the same component must be untouched.
        assert!(out.contains(r#"variant === "danger""#), "got:\n{out}");
    }

    // ---- story fixtures (#14459) -------------------------------------

    fn fixture_project(
        slots: Vec<SlotDecl>,
        values: &[(&str, &str)],
        require_runtime: bool,
    ) -> ProjectFiles {
        let m = component("Badge", slots, vec![]);
        from_pipeline_with_options(
            &m,
            &single_box_layout("Badge"),
            &empty_style("Badge"),
            &EmitOptions {
                emit_project: true,
                require_runtime,
                slot_values: values
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
                ..EmitOptions::default()
            },
        )
        .unwrap()
        .project
        .unwrap()
    }

    #[test]
    fn fixtures_become_initial_properties_on_the_view() {
        let project = fixture_project(
            vec![
                slot("label", SlotType::Text, true),
                slot(
                    "variant",
                    SlotType::OneOf(vec!["primary".into(), "danger".into()]),
                    false,
                ),
            ],
            &[("label", "Overdue"), ("variant", "danger")],
            false,
        );

        assert!(
            project.main_cpp.contains(
                r#"initialProperties.insert(QStringLiteral("label"), QStringLiteral("Overdue"));"#
            ),
            "got:\n{}",
            project.main_cpp
        );
        assert!(
            project.main_cpp.contains(
                r#"initialProperties.insert(QStringLiteral("variant"), QStringLiteral("danger"));"#
            ),
            "got:\n{}",
            project.main_cpp
        );
        assert!(
            project
                .main_cpp
                .contains("view.setInitialProperties(initialProperties);"),
            "got:\n{}",
            project.main_cpp
        );
    }

    #[test]
    fn fixtures_do_not_change_the_reusable_component_qml() {
        let slots = || {
            vec![slot(
                "variant",
                SlotType::OneOf(vec!["primary".into(), "danger".into()]),
                false,
            )]
        };
        let m = component("Badge", slots(), vec![]);
        let render = |values: &[(&str, &str)]| {
            from_pipeline_with_options(
                &m,
                &single_box_layout("Badge"),
                &empty_style("Badge"),
                &EmitOptions {
                    emit_project: true,
                    slot_values: values
                        .iter()
                        .map(|(k, v)| (k.to_string(), v.to_string()))
                        .collect(),
                    ..EmitOptions::default()
                },
            )
            .unwrap()
            .output
        };

        // The component artifact is shared by every story and by real hosts.
        // Only the shell may differ per story.
        assert_eq!(
            render(&[("variant", "danger")]),
            render(&[("variant", "primary")])
        );
        assert_eq!(render(&[("variant", "danger")]), render(&[]));
    }

    /// #15428 security review: backslash + CR + quote in a fixture used to
    /// close the C++ literal through line splicing, letting the rest of the
    /// fixture compile as C++. Only printable ASCII may reach main.cpp now,
    /// and the CR must be an octal escape.
    #[test]
    fn cpp_fixture_literals_cannot_be_split_or_closed() {
        let attack = "x\\\r\"); puts(\"pwned\"); //";
        // The same text as a JSON list, the form list fixtures arrive in.
        let as_json_list = r#"["x\\\r\"); puts(\"pwned\"); //"]"#;
        let list = SlotType::List(Box::new(mosmodel_compiler::ListInnerType::Text));
        for literal in [
            qvariant_literal_for_fixture(&SlotType::Text, attack),
            qvariant_literal_for_fixture(&list, as_json_list),
        ] {
            assert!(
                literal.chars().all(|c| (' '..='~').contains(&c)),
                "only printable ASCII may reach main.cpp: {literal:?}"
            );
            assert!(literal.contains("x\\\\\\015\\\""), "escaped as \\\\ \\015 \\\": {literal}");
        }
        assert_eq!(escape_cpp_string("a?b"), "a\\?b");
        // Three octal digits exactly, so a following digit is not absorbed.
        assert_eq!(escape_cpp_string("\u{7f}1"), "\\1771");
        // Up to U+00FF is octal; above that, universal character names.
        assert_eq!(
            escape_cpp_string("\u{85}é🙂\u{100}"),
            "\\205\\351\\U0001F642\\u0100"
        );
    }

    /// #15428: list fixtures become QVariantLists for `initialProperties`.
    #[test]
    fn list_fixtures_render_as_qvariant_lists() {
        let rows = mosmodel_compiler::SlotType::List(Box::new(mosmodel_compiler::ListInnerType::List(Box::new(mosmodel_compiler::ListInnerType::Text))));
        assert_eq!(
            qvariant_literal_for_fixture(&rows, r#"[["A","a"]]"#),
            "QVariant(QVariantList{QVariant(QVariantList{QVariant(QStringLiteral(\"A\")), QVariant(QStringLiteral(\"a\"))})})"
        );
        let quoted = qvariant_literal_for_fixture(&rows, r#"[["x\"y"]]"#);
        assert!(!quoted.contains("x\"y\""), "raw quote must not survive: {quoted}");
        assert_eq!(
            qvariant_literal_for_fixture(&rows, r#"["flat"]"#),
            "QVariant(QVariantList{})"
        );
    }

    #[test]
    fn fixtures_render_as_typed_cpp_literals() {
        let project = fixture_project(
            vec![
                slot("count", SlotType::Number, false),
                slot("disabled", SlotType::Bool, false),
            ],
            &[("count", "42"), ("disabled", "true")],
            false,
        );

        // `property real count` / `property bool disabled` are typed, so a
        // QStringLiteral here would be coerced or rejected at load.
        assert!(
            project
                .main_cpp
                .contains(r#"initialProperties.insert(QStringLiteral("count"), 42.0);"#),
            "got:\n{}",
            project.main_cpp
        );
        assert!(
            project
                .main_cpp
                .contains(r#"initialProperties.insert(QStringLiteral("disabled"), true);"#),
            "got:\n{}",
            project.main_cpp
        );
    }

    #[test]
    fn unparseable_fixtures_stay_valid_cpp() {
        let project = fixture_project(
            vec![slot("count", SlotType::Number, false)],
            &[("count", "lots")],
            false,
        );

        // A bare `lots` would not compile, hiding the bad fixture behind a
        // build failure in generated output.
        assert!(
            project.main_cpp.contains(
                r#"initialProperties.insert(QStringLiteral("count"), QStringLiteral("lots"));"#
            ),
            "got:\n{}",
            project.main_cpp
        );
    }

    #[test]
    fn fixtures_are_escaped_in_cpp_literals() {
        let project = fixture_project(
            vec![slot("label", SlotType::Text, true)],
            &[("label", "say \"hi\"")],
            false,
        );

        assert!(
            project.main_cpp.contains(r#"QStringLiteral("say \"hi\"")"#),
            "got:\n{}",
            project.main_cpp
        );
    }

    #[test]
    fn fixtures_for_undeclared_slots_are_skipped() {
        let project = fixture_project(
            vec![slot("label", SlotType::Text, true)],
            &[("label", "Overdue"), ("nonesuch", "ignored")],
            false,
        );

        // setInitialProperties warns at runtime for an unknown property. A
        // silent warning in a demo app is worse than not showing the value;
        // reporting the bad name is fixture validation's job (#14435).
        assert!(
            !project.main_cpp.contains("nonesuch"),
            "got:\n{}",
            project.main_cpp
        );
        assert!(project.main_cpp.contains(r#"QStringLiteral("Overdue")"#));
    }

    #[test]
    fn require_runtime_ignores_fixtures() {
        let project = fixture_project(
            vec![slot("label", SlotType::Text, true)],
            &[("label", "Overdue")],
            true,
        );

        // The strict shell builds its initial properties from
        // mosaicHost.propsRequired() and is defined to take every value from
        // the runtime. A fixture must not become a value it cannot have.
        assert!(
            !project.main_cpp.contains("Overdue"),
            "got:\n{}",
            project.main_cpp
        );
        assert!(project.main_cpp.contains("mosaicHost.propsRequired()"));
    }

    // ---- opacity (#14708) --------------------------------------------

    fn opacity_qml(base: Vec<(&str, &str)>, disabled_state: Option<&str>) -> String {
        let c = component(
            "B",
            vec![
                slot("label", SlotType::Text, true),
                slot("disabled", SlotType::Bool, false),
            ],
            vec![],
        );
        let mut states = Vec::new();
        if let Some(value) = disabled_state {
            states.push(StateStyle {
                state: "disabled".to_string(),
                slot: Some("disabled".to_string()),
                slot_is_bool: true,
                props: vec![StyleProp {
                    name: "opacity".to_string(),
                    value: value.to_string(),
                }],
                transitions: vec![],
            });
        }
        let s = StyleDef {
            component_name: "B".to_string(),
            parts: vec![PartStyle {
                name: "panel".to_string(),
                base: base
                    .into_iter()
                    .map(|(n, v)| StyleProp {
                        name: n.to_string(),
                        value: v.to_string(),
                    })
                    .collect(),
                transitions: vec![],
                states,
            }],
        };
        let l = LayoutDef {
            component_name: "B".to_string(),
            root: LayoutNode {
                tag: "Box".to_string(),
                part_name: Some("panel".to_string()),
                props: Vec::new(),
                children: Vec::new(),
            },
        };
        from_pipeline(&c, &l, &s).expect("emit ok").output
    }

    #[test]
    fn base_opacity_lowers_to_the_item_property() {
        let out = opacity_qml(vec![("background", "#111111"), ("opacity", "0.4")], None);
        assert!(out.contains("opacity: 0.4"), "got:\n{out}");
    }

    #[test]
    fn a_bool_slot_state_drives_opacity() {
        // The case this exists for: UI57's `state disabled { opacity: … }`.
        // A base-only lowering would leave the disabled treatment unlowered,
        // which is the gap #14639 is about.
        let out = opacity_qml(vec![("opacity", "1")], Some("0.4"));
        assert!(
            out.contains("opacity: ( (disabled) ) ? 0.4 : 1"),
            "got:\n{out}"
        );
    }

    #[test]
    fn a_state_opacity_with_no_base_falls_back_to_fully_opaque() {
        let out = opacity_qml(vec![("background", "#111111")], Some("0.4"));
        assert!(
            out.contains("opacity: ( (disabled) ) ? 0.4 : 1"),
            "got:\n{out}"
        );
    }

    #[test]
    fn a_part_without_opacity_emits_none() {
        // Emitting `opacity: 1` everywhere would be noise and would defeat
        // Qt's own default.
        let out = opacity_qml(vec![("background", "#111111")], None);
        assert!(!out.contains("opacity:"), "got:\n{out}");
    }

    #[test]
    fn a_non_numeric_opacity_is_not_emitted() {
        // A percentage or calc() has no QML form here; emitting it verbatim
        // would produce invalid QML rather than a missing property.
        let out = opacity_qml(vec![("opacity", "40%")], None);
        assert!(!out.contains("opacity:"), "got:\n{out}");
    }


    #[test]
    fn a_host_control_honours_opacity_like_a_box_does() {
        // #14741 added opacity to Qt's three Rectangle paint builders. Host
        // controls are a fourth path none of them reach, so a `Box` part
        // honoured an authored opacity while a `HostButton` part silently
        // ignored it on the same backend (#14775).
        let c = component(
            "B",
            vec![
                slot("label", SlotType::Text, true),
                slot("disabled", SlotType::Bool, false),
            ],
            vec![],
        );
        let l = LayoutDef {
            component_name: "B".to_string(),
            root: LayoutNode {
                tag: "HostButton".to_string(),
                part_name: Some("button".to_string()),
                props: vec![LayoutProp {
                    name: "label".to_string(),
                    value: LayoutPropValue::SlotRef("label".to_string()),
                }],
                children: Vec::new(),
            },
        };
        let s = StyleDef {
            component_name: "B".to_string(),
            parts: vec![PartStyle {
                name: "button".to_string(),
                base: vec![StyleProp {
                    name: "opacity".to_string(),
                    value: "1".to_string(),
                }],
                transitions: vec![],
                states: vec![StateStyle {
                    state: "disabled".to_string(),
                    slot: Some("disabled".to_string()),
                    slot_is_bool: true,
                    props: vec![StyleProp {
                        name: "opacity".to_string(),
                        value: "0.4".to_string(),
                    }],
                    transitions: vec![],
                }],
            }],
        };
        let out = from_pipeline(&c, &l, &s).expect("emit ok").output;

        assert!(
            out.contains("opacity: ( (disabled) ) ? 0.4 : 1"),
            "got:\n{out}"
        );
        // On the control, not on its background Rectangle: opacity is an Item
        // property, so here it composites the control, its text and its
        // background. On the Rectangle it would fade the fill and leave the
        // label at full strength.
        let opacity_at = out.find("opacity:").expect("opacity");
        let background_at = out.find("background: Rectangle").unwrap_or(usize::MAX);
        assert!(opacity_at < background_at, "got:\n{out}");
    }

    // ---- host controls read part styles (#14780) ---------------------

    fn styled_host_with_base(tag: &str, props: Vec<LayoutProp>, base: Vec<StyleProp>) -> String {
        let c = component(
            "P",
            vec![
                slot("label", SlotType::Text, true),
                slot("value", SlotType::Text, false),
                slot("num", SlotType::Number, false),
                slot("on", SlotType::Bool, false),
            ],
            vec![],
        );
        let l = LayoutDef {
            component_name: "P".to_string(),
            root: LayoutNode {
                tag: tag.to_string(),
                part_name: Some("ctl".to_string()),
                props,
                children: Vec::new(),
            },
        };
        let s = StyleDef {
            component_name: "P".to_string(),
            parts: vec![PartStyle {
                name: "ctl".to_string(),
                base,
                transitions: vec![],
                states: vec![],
            }],
        };
        from_pipeline(&c, &l, &s).expect("emit ok").output
    }

    fn styled_host(tag: &str, props: Vec<LayoutProp>) -> String {
        styled_host_with_base(
            tag,
            props,
            vec![
                StyleProp {
                    name: "padding".to_string(),
                    value: "37".to_string(),
                },
                StyleProp {
                    name: "background".to_string(),
                    value: "#abcdef".to_string(),
                },
            ],
        )
    }

    fn slot_prop(name: &str, slot_name: &str) -> LayoutProp {
        LayoutProp {
            name: name.to_string(),
            value: LayoutPropValue::SlotRef(slot_name.to_string()),
        }
    }

    #[test]
    fn every_host_control_applies_authored_padding() {
        // Before this, only HostButton read part styles: authored padding,
        // background and opacity were silently dropped on five other host
        // primitives, on Qt alone. React, SwiftUI and XAML style them all.
        for (tag, props) in [
            ("HostButton", vec![slot_prop("label", "label")]),
            ("HostCheckbox", vec![slot_prop("checked", "on")]),
            ("HostRadio", vec![slot_prop("checked", "on")]),
            ("HostInput", vec![slot_prop("value", "value")]),
            ("HostSlider", vec![slot_prop("value", "num")]),
            ("HostNumberInput", vec![slot_prop("value", "num")]),
        ] {
            let out = styled_host(tag, props);
            assert!(
                out.contains("Padding: 37"),
                "{tag} dropped authored padding, got:\n{out}"
            );
        }
    }

    #[test]
    fn every_host_control_preserves_directional_padding() {
        let base = || {
            vec![
                StyleProp {
                    name: "padding".to_string(),
                    value: "37".to_string(),
                },
                StyleProp {
                    name: "padding-left".to_string(),
                    value: "11".to_string(),
                },
                StyleProp {
                    name: "padding-top".to_string(),
                    value: "12".to_string(),
                },
                StyleProp {
                    name: "padding-right".to_string(),
                    value: "13".to_string(),
                },
                StyleProp {
                    name: "padding-bottom".to_string(),
                    value: "14".to_string(),
                },
            ]
        };
        for (tag, props) in [
            ("HostButton", vec![slot_prop("label", "label")]),
            ("HostCheckbox", vec![slot_prop("checked", "on")]),
            ("HostRadio", vec![slot_prop("checked", "on")]),
            ("HostInput", vec![slot_prop("value", "value")]),
            ("HostSlider", vec![slot_prop("value", "num")]),
            ("HostNumberInput", vec![slot_prop("value", "num")]),
        ] {
            let out = styled_host_with_base(tag, props, base());
            for expected in [
                "leftPadding: 11",
                "topPadding: 12",
                "rightPadding: 13",
                "bottomPadding: 14",
            ] {
                assert!(
                    out.contains(expected),
                    "{tag} dropped {expected}, got:\n{out}"
                );
            }
        }

        let out = styled_host_with_base(
            "HostButton",
            vec![slot_prop("label", "label")],
            vec![sp("padding", "37"), sp("padding-left", "11")],
        );
        for inherited in [
            "topPadding: 37",
            "rightPadding: 37",
            "bottomPadding: 37",
        ] {
            assert!(out.contains(inherited), "shorthand fallback: {out}");
        }
    }

    #[test]
    fn a_slider_keeps_its_groove() {
        // A Slider's `background` IS its groove. Replacing it with a filled
        // rectangle would delete the control's own visual rather than
        // decorate it, so background is deliberately not applied there --
        // unlike padding, which is an ordinary Control property.
        let out = styled_host("HostSlider", vec![slot_prop("value", "num")]);
        assert!(out.contains("Padding: 37"), "got:\n{out}");
        assert!(!out.to_lowercase().contains("abcdef"), "got:\n{out}");
    }

    #[test]
    fn a_checkable_control_uses_its_own_text_colour_property() {
        // `palette.buttonText` is a Button property; a CheckBox labels
        // through `palette.windowText`. Emitting the button one here would
        // be inert rather than wrong-looking, which is worse.
        let c = component("P", vec![slot("on", SlotType::Bool, false)], vec![]);
        let l = LayoutDef {
            component_name: "P".to_string(),
            root: LayoutNode {
                tag: "HostCheckbox".to_string(),
                part_name: Some("ctl".to_string()),
                props: vec![slot_prop("checked", "on")],
                children: Vec::new(),
            },
        };
        let s = StyleDef {
            component_name: "P".to_string(),
            parts: vec![PartStyle {
                name: "ctl".to_string(),
                base: vec![StyleProp {
                    name: "color".to_string(),
                    value: "#123456".to_string(),
                }],
                transitions: vec![],
                states: vec![],
            }],
        };
        let out = from_pipeline(&c, &l, &s).expect("emit ok").output;
        assert!(out.contains("palette.windowText:"), "got:\n{out}");
        assert!(!out.contains("palette.buttonText:"), "got:\n{out}");
    }

    // -------- Test: HostInput `disabled` --------

    /// UI58 — Qt spells availability positively (`enabled`), so the bound
    /// expression is negated. `readOnly` stays a separate prop: a read-only
    /// TextInput still takes focus, a disabled one does not (#14772).
    #[test]
    fn host_input_disabled_emits_negated_enabled() {
        let m = component(
            "X",
            vec![
                slot("user-text", SlotType::Text, true),
                slot("off", SlotType::Bool, false),
            ],
            vec![],
        );
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "HostInput".to_string(),
                part_name: None,
                props: vec![
                    LayoutProp {
                        name: "value".to_string(),
                        value: LayoutPropValue::SlotRef("user-text".to_string()),
                    },
                    LayoutProp {
                        name: "disabled".to_string(),
                        value: LayoutPropValue::SlotRef("off".to_string()),
                    },
                ],
                children: Vec::new(),
            },
        };
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(out.contains("enabled: !off"), "got:\n{out}");
        assert!(!out.contains("readOnly:"), "got:\n{out}");
    }

}

// =====================================================================
// #15155 -- one writer per QML property
//
// A QML object may assign a property exactly once. "Property value set
// multiple times" is a hard `qmlcachegen` error, not a warning, so two
// writers landing on one object take the whole app's build down.
//
// That is not hypothetical: authoring `color` on mosaic-pkg-grid's
// `cell-editor` part made the part style and the enclosing cell's text
// style both write `color:` onto one TextInput, and the Trestle build
// failed at `TaskApp.qml:2354:109` -- three packages downstream of the
// authored value, in a product that does not own the part.
//
// Note the instrument: `qmllint` does NOT detect this. It reports zero
// problems on the exact file `qmlcachegen` rejects, so a clean lint says
// nothing about whether generated QML compiles.
// =====================================================================
#[cfg(test)]
mod qml_property_ownership_tests {
    use super::*;

    #[test]
    fn a_top_level_assignment_is_recognised() {
        assert_eq!(qml_top_level_property("color: \"#cccccc\""), Some("color"));
        assert_eq!(qml_top_level_property("font.pixelSize: 13"), Some("font.pixelSize"));
        assert_eq!(
            qml_top_level_property("background: Rectangle {"),
            Some("background")
        );
        assert_eq!(qml_top_level_property("anchors.fill: parent"), Some("anchors.fill"));
    }

    /// A NESTED line must not be mistaken for the object's own property.
    /// `background: Rectangle { color: ... }` contains a `color:` that
    /// belongs to the Rectangle, and treating it as the control's would
    /// suppress the control's real colour.
    #[test]
    fn a_nested_line_is_not_a_top_level_assignment() {
        assert_eq!(qml_top_level_property("    color: \"transparent\""), None);
        assert_eq!(qml_top_level_property("    border.width: 1"), None);
    }

    /// `Binding on font.pixelSize { ... }` contains a colon but assigns no
    /// property of its own here. Splitting naively on `:` would invent a
    /// property named `Binding on font.pixelSize { when`.
    #[test]
    fn a_binding_block_is_not_an_assignment() {
        assert_eq!(
            qml_top_level_property(
                "Binding on font.pixelSize { when: ok; value: 1; restoreMode: Binding.RestoreBindingOrValue }"
            ),
            None
        );
        assert_eq!(qml_top_level_property("}"), None);
        assert_eq!(qml_top_level_property(""), None);
    }

    /// The conflict that broke the build: a part style and a cell text
    /// style both naming `color`. The part is more specific and wins; the
    /// cell keeps everything the part does not claim.
    #[test]
    fn the_more_specific_source_owns_a_contested_property() {
        let typography: Vec<String> = vec![];
        let part = vec![
            "leftPadding: 0".to_string(),
            "color: \"#cccccc\"".to_string(),
        ];
        let cell = vec![
            "anchors.fill: parent".to_string(),
            "color: (sel) ? \"#fff\" : \"#000\"".to_string(),
            "font.family: \"monospace\"".to_string(),
        ];
        let deduped = qml_dedupe_sources(&[&typography, &part, &cell]);
        let (part_out, cell_out) = (&deduped[1], &deduped[2]);
        assert!(part_out.iter().any(|l| l == "color: \"#cccccc\""));
        assert!(
            !cell_out.iter().any(|l| l.starts_with("color:")),
            "the cell's colour must be suppressed, got {cell_out:?}"
        );
        // exactly one `color:` across everything written into the object
        let total = part_out
            .iter()
            .chain(cell_out.iter())
            .filter(|l| qml_top_level_property(l) == Some("color"))
            .count();
        assert_eq!(total, 1, "a QML object may assign `color` exactly once");
        // and the cell still contributes what it alone declares
        assert!(cell_out.iter().any(|l| l == "font.family: \"monospace\""));
        assert!(cell_out.iter().any(|l| l == "anchors.fill: parent"));
    }

    /// The precedence the old hand-rolled filter encoded: a live
    /// typography binding outranks both style sources for font.pixelSize.
    #[test]
    fn a_live_typography_binding_still_outranks_the_styles() {
        let typography = vec!["font.pixelSize: 14".to_string()];
        let part: Vec<String> = vec![];
        let cell = vec!["font.pixelSize: 13".to_string(), "color: \"#eee\"".to_string()];
        let deduped = qml_dedupe_sources(&[&typography, &part, &cell]);
        let cell_out = &deduped[2];
        assert!(!cell_out.iter().any(|l| l.starts_with("font.pixelSize:")));
        assert!(cell_out.iter().any(|l| l.starts_with("color:")));
    }

    /// REACHABLE REGRESSION. A state condition is interpolated verbatim
    /// into the generated line by `conditional_color_expr`, and an
    /// authored condition may compare against a string containing a
    /// brace: `state-when-danger: mode == "{"`. Counting braces in raw
    /// text read that dropped `color:` line as opening a block, and the
    /// skip then swallowed every line after it -- the control silently
    /// lost its font. This is the exact shape of the #15155 repro, with
    /// one authored character changed.
    #[test]
    fn a_brace_inside_an_authored_string_does_not_swallow_the_rest() {
        let part = vec!["color: \"#cccccc\"".to_string()];
        let cell = vec![
            "anchors.fill: parent".to_string(),
            "color: ( mode == \"{\" ) ? \"#ff0000\" : \"#000000\"".to_string(),
            "font.family: \"monospace\"".to_string(),
            "font.pixelSize: 13".to_string(),
        ];
        let deduped = qml_dedupe_sources(&[&part, &cell]);
        let out = &deduped[1];
        assert!(
            out.iter().any(|l| l == "font.family: \"monospace\""),
            "the font must survive a dropped colour whose value contains a brace: {out:?}"
        );
        assert!(
            out.iter().any(|l| l == "font.pixelSize: 13"),
            "nothing after the dropped line may be swallowed: {out:?}"
        );
        assert!(!out.iter().any(|l| l.starts_with("color:")));
    }

    /// The mirror case: a brace inside a string must not close a block
    /// EARLY, which would re-parent the block's tail onto the control and
    /// strand its real `}`.
    #[test]
    fn a_closing_brace_inside_a_string_does_not_end_a_block_early() {
        let winner = vec!["background: Item {".to_string(), "}".to_string()];
        let loser = vec![
            "background: Rectangle {".to_string(),
            "    color: ( m == \"}\" ) ? \"#fff\" : \"#000\"".to_string(),
            "    radius: 4".to_string(),
            "}".to_string(),
            "opacity: 0.5".to_string(),
        ];
        let deduped = qml_dedupe_sources(&[&winner, &loser]);
        let out = &deduped[1];
        assert_eq!(
            out,
            &vec!["opacity: 0.5".to_string()],
            "the whole Rectangle must go -- no orphaned child, no stray brace: {out:?}"
        );
    }

    #[test]
    fn brace_delta_ignores_braces_inside_strings() {
        assert_eq!(qml_brace_delta("background: Rectangle {"), 1);
        assert_eq!(qml_brace_delta("}"), -1);
        assert_eq!(qml_brace_delta("color: ( m == \"{\" ) ? \"a\" : \"b\""), 0);
        assert_eq!(qml_brace_delta("color: ( m == \"}\" ) ? \"a\" : \"b\""), 0);
        assert_eq!(qml_brace_delta("text: \"a \\\" { b\""), 0);
        assert_eq!(qml_brace_delta("anchors.fill: parent"), 0);
    }

    /// Dropping a line that OPENS a block must drop the block. Otherwise
    /// the children are re-parented onto the control -- a nested
    /// `color: "transparent"` would become the control's own colour, or
    /// the stray `}` would fail to parse.
    #[test]
    fn dropping_a_block_opener_drops_its_children() {
        let winner = vec!["background: Item {".to_string(), "}".to_string()];
        let loser = vec![
            "background: Rectangle {".to_string(),
            "    color: \"transparent\"".to_string(),
            "    radius: 4".to_string(),
            "}".to_string(),
            "opacity: 0.5".to_string(),
        ];
        let deduped = qml_dedupe_sources(&[&winner, &loser]);
        let out = &deduped[1];
        assert_eq!(
            out,
            &vec!["opacity: 0.5".to_string()],
            "the whole Rectangle block must go, and nothing after it"
        );
    }
}

/// UI48 ENV4 (§7.6): every shell with a host tells the runtime its window's
/// environment.
#[cfg(test)]
mod environment_observer_tests {
    use super::*;

    fn main_cpp(require_runtime: bool) -> String {
        build_main_cpp("Card", "Mosaic.Card", &[], 0, require_runtime, &HashMap::new(), &[])
    }

    #[test]
    fn both_shells_observe_the_window_through_the_host() {
        for require_runtime in [false, true] {
            let main = main_cpp(require_runtime);
            let define = main
                .find("static void mosaicObserveEnvironment(QQuickView &view, MosaicHost &host)")
                .unwrap_or_else(|| panic!("observer defined:\n{main}"));
            let call = main
                .find("mosaicObserveEnvironment(view, mosaicHost);\n")
                .unwrap_or_else(|| panic!("observer installed:\n{main}"));
            let show = main.rfind("view.show();").unwrap();
            assert!(define < main.find("int main(").unwrap());
            assert!(call < show, "the first report precedes show:\n{main}");
            for wiring in [
                "&QWindow::widthChanged",
                "&QWindow::heightChanged",
                "&QStyleHints::colorSchemeChanged",
                "MosaicHost::environmentReport(view.width(), view.height(), mosaicPrefersDark())",
                "if (host.isSettling()) {\n      retry->start();",
                "if (response.contains(QStringLiteral(\"error\"))) {",
            ] {
                assert!(main.contains(wiring), "{wiring}:\n{main}");
            }
            // A refusal is logged before anything is applied: its props are an
            // empty map, and applying them would blank the screen.
            assert!(
                main.find("response.contains(QStringLiteral(\"error\"))").unwrap()
                    < main.find("\"applyMosaicResponse\",\n                                Q_ARG").unwrap()
            );
        }
        // Without a host there is nothing to observe with.
        let sample = main_cpp(false);
        let guarded = sample.find("#if MOSAIC_HAS_HOST\n#include <QDebug>").unwrap();
        assert!(guarded < sample.find("static void mosaicObserveEnvironment").unwrap());
    }
}

/// UI48 §7.10 (ENV2/ENV3 on Qt): a layout variant is a root QML type of its
/// own, and a shell with variants chooses its root from the window.
#[cfg(test)]
mod layout_variant_tests {
    use super::*;

    fn compile(mil: &str, mll: &str) -> (MosmodelComponent, LayoutDef, StyleDef) {
        let model = mosmodel_compiler::compile(mil).expect("mil");
        let layout = moslayout_compiler::compile(mll, Some(&model.descriptor_json)).expect("mll");
        let style = mosstyle_compiler::compile("style Card { }", Some(&layout.part_map_json))
            .expect("msl")
            .def;
        (model.component, layout.def, style)
    }

    fn card() -> (MosmodelComponent, LayoutDef, StyleDef) {
        compile(
            "component Card { slot label : text ; slot count : number ; emit onTap ; }",
            "layout Card { Column [ root ] { Text [ heading ] ( content : slot: label ) \
             HostButton [ tap ] ( label : \"Tap\" , onClick : emit: onTap ) } }",
        )
    }

    fn choice(variant: &str, conditions: &[(&str, &str)]) -> LayoutChoice {
        LayoutChoice {
            variant: variant.to_string(),
            conditions: conditions
                .iter()
                .map(|(axis, value)| (axis.to_string(), value.to_string()))
                .collect(),
            native_table_models: 0,
        }
    }

    fn touch() -> LayoutChoice {
        choice("touch", &[("pointer", "coarse")])
    }

    fn project(require_runtime: bool, layout_variants: Vec<LayoutChoice>) -> ProjectFiles {
        let (model, layout, style) = card();
        let options = EmitOptions {
            emit_project: true,
            require_runtime,
            layout_variants,
            ..EmitOptions::default()
        };
        from_pipeline_with_options(&model, &layout, &style, &options)
            .expect("project")
            .project
            .expect("project files")
    }

    #[test]
    fn variant_type_names_are_pascal_case_and_refuse_unusable_names() {
        assert_eq!(
            variant_type_name("EngramApp", "touch").as_deref(),
            Some("EngramAppTouch")
        );
        assert_eq!(
            variant_type_name("Card", "task-list").as_deref(),
            Some("CardTaskList")
        );
        assert_eq!(
            variant_type_name("Card", "big_screen").as_deref(),
            Some("CardBigScreen")
        );
        assert_eq!(variant_type_name("Card", "x2").as_deref(), Some("CardX2"));
        for bad in ["", "-", "_", "a--b", "a-", "a b", "a.b", "a$b", "a\"b", "é"] {
            assert_eq!(variant_type_name("Card", bad), None, "{bad:?}");
        }
    }

    /// The variant's root is the root a default layout gets for the same
    /// tree, plus the one line naming it: so its interface -- the slot
    /// properties, the signals, the `mosaicEvent` payloads the host reads,
    /// `applyMosaicResponse` -- is the default's, by construction.
    #[test]
    fn a_variant_root_is_the_default_root_plus_the_line_naming_it() {
        let (model, layout, style) = card();
        let default = from_pipeline(&model, &layout, &style).unwrap().output;
        let variant = from_pipeline_variant(&model, &layout, &style, "touch")
            .unwrap()
            .output;
        let line = "    // Layout variant: touch, the QML type CardTouch (UI48 §7.10)\n";
        assert_eq!(variant.matches(line).count(), 1, "{variant}");
        assert_eq!(variant.replacen(line, "", 1), default);
        assert!(variant.find("    // Component: Card\n").unwrap() < variant.find(line).unwrap());
        for surface in [
            "    property string label: \"\"\n",
            "    signal tap()\n",
            "    signal mosaicEvent(var event)\n",
            "mosaicEvent({ \"event\": \"onTap\" })",
            "    function applyMosaicResponse(response) {\n",
        ] {
            assert!(variant.contains(surface), "{surface}\n{variant}");
        }
        // A native-complete shell mounts its variants strictly, as its
        // default: the host is required and events go through the strict
        // handler.
        let strict_options = EmitOptions {
            require_runtime: true,
            ..EmitOptions::default()
        };
        let strict =
            from_pipeline_variant_with_options(&model, &layout, &style, "touch", &strict_options)
                .unwrap()
                .output;
        let strict_default = from_pipeline_with_options(&model, &layout, &style, &strict_options)
            .unwrap()
            .output;
        assert_eq!(strict.replacen(line, "", 1), strict_default);
        assert!(strict.contains("    required property var mosaicHost\n"), "{strict}");
        assert!(strict.contains("mosaicHost.handleRequiredEvent(event)"), "{strict}");
    }

    #[test]
    fn a_variant_may_not_take_an_unusable_or_owned_name() {
        let (model, layout, style) = card();
        let error = from_pipeline_variant(&model, &layout, &style, "a b").unwrap_err();
        assert!(error.to_string().contains("cannot name a QML type"), "{error}");
        // `Mosaic` + `host` would be the shell's `MosaicHost`, and so on for
        // every name the shell owns.
        let (model, layout, style) = compile(
            "component Mosaic { slot label : text ; }",
            "layout Mosaic { Text [ root ] ( content : slot: label ) }",
        );
        for variant in ["host", "table-model", "layout_rule", "file-dialogs"] {
            let error = from_pipeline_variant(&model, &layout, &style, variant).unwrap_err();
            assert!(
                error.to_string().contains("Qt shell already owns"),
                "{variant}: {error}"
            );
            let options = EmitOptions {
                emit_project: true,
                layout_variants: vec![choice(variant, &[])],
                ..EmitOptions::default()
            };
            assert!(
                from_pipeline_with_options(&model, &layout, &style, &options).is_err(),
                "{variant}"
            );
        }
        assert!(from_pipeline_variant(&model, &layout, &style, "touch").is_ok());
    }

    #[test]
    fn a_layout_choice_that_cannot_be_written_into_the_project_is_refused() {
        let (model, layout, style) = card();
        let refused = |choices: Vec<LayoutChoice>| {
            let options = EmitOptions {
                emit_project: true,
                layout_variants: choices,
                ..EmitOptions::default()
            };
            from_pipeline_with_options(&model, &layout, &style, &options).is_err()
        };
        assert!(!refused(vec![touch()]));
        assert!(refused(vec![choice("a\"b", &[("pointer", "coarse")])]));
        assert!(
            refused(vec![choice("touch", &[("size-class", "compact")])]),
            "a manifest key, not a wire name"
        );
        assert!(refused(vec![choice("touch", &[("pointer", "co\"arse")])]));
        assert!(refused(vec![choice("touch", &[("pointer", "co?arse")])]));
        assert!(refused(vec![choice("touch", &[("pointer", "")])]));
        assert!(refused(vec![choice("touch", &[("", "coarse")])]));
        // Chosen twice -- by the same string, or by two strings that name one
        // QML type, which the module would register twice.
        assert!(refused(vec![touch(), touch()]));
        assert!(refused(vec![
            touch(),
            choice("Touch", &[("pointer", "coarse")])
        ]));
        assert!(refused(vec![
            choice("task-list", &[]),
            choice("task_list", &[])
        ]));
        assert!(!refused(vec![choice("task-list", &[]), choice("tasks", &[])]));
        // Without a project nothing is written, so nothing is checked.
        let options = EmitOptions {
            layout_variants: vec![touch(), touch()],
            ..EmitOptions::default()
        };
        assert!(from_pipeline_with_options(&model, &layout, &style, &options).is_ok());
    }

    #[test]
    fn the_project_compiles_each_variant_as_its_own_qml_type() {
        let files = project(false, vec![touch(), choice("task-list", &[])]);
        assert!(
            files.cmake_lists.ends_with(concat!(
                "set_source_files_properties(Card.touch.qml PROPERTIES QT_QML_SOURCE_TYPENAME CardTouch)\n",
                "qt_target_qml_sources(Card QML_FILES Card.touch.qml)\n",
                "set_source_files_properties(Card.task-list.qml PROPERTIES QT_QML_SOURCE_TYPENAME CardTaskList)\n",
                "qt_target_qml_sources(Card QML_FILES Card.task-list.qml)\n",
            )),
            "{}",
            files.cmake_lists
        );
        // The default is still the module's first file, exactly as before.
        assert!(files.cmake_lists.contains("  QML_FILES Card.qml\n)\n"));
        assert!(
            files.qmldir.ends_with(
                "Card 1.0 Card.qml\nCardTouch 1.0 Card.touch.qml\nCardTaskList 1.0 Card.task-list.qml\n"
            ),
            "{}",
            files.qmldir
        );
    }

    #[test]
    fn both_shells_select_at_startup_and_switch_on_every_report() {
        for require_runtime in [false, true] {
            let main = project(require_runtime, vec![touch()]).main_cpp;
            // The rules as data, keyed by wire names, and select_variant.
            assert!(
                main.contains(
                    "      {\"touch\", \"qrc:/qt/qml/Mosaic/Card/Card.touch.qml\", {{\"pointer\", \"coarse\"}}},\n"
                ),
                "{main}"
            );
            for piece in [
                "struct MosaicLayoutRule\n{\n",
                "static QString mosaicLayoutVariant(const QVariantMap &environment)\n",
                "if (environment.value(QString::fromLatin1(axis)).toString() != QLatin1String(value)) {",
                "if (holds) return QString::fromLatin1(rule.variant);",
                "  return QUrl(QStringLiteral(\"qrc:/qt/qml/Mosaic/Card/Card.qml\"));\n",
                "static void mosaicSwitchLayout(QQuickView &view, MosaicHost &host, const QVariantMap &environment)\n",
                "  if (selected == showing || !mosaicIsLayoutRoot(showing)) return;\n",
                "    mosaicMountLayout(view, showing, properties);\n",
                "  if (view.rootObject() != nullptr) host.attach(view.rootObject());\n",
            ] {
                assert!(main.contains(piece), "{piece}\n{main}");
            }
            // The observer never switches inside the signal that noticed the
            // change: each report, after its settle check, starts one
            // zero-interval timer (coalescing a burst of ticks), and the
            // timer re-reads the window and checks for a settle again when it
            // fires.
            for piece in [
                "  auto *layoutSwitch = new QTimer(&host);\n  layoutSwitch->setSingleShot(true);\n",
                "  const auto report = [&view, &host, retry, layoutSwitch]() {\n",
                "    if (!layoutSwitch->isActive()) layoutSwitch->start(0);\n",
            ] {
                assert!(main.contains(piece), "{piece}\n{main}");
            }
            let timer = main
                .find("QObject::connect(layoutSwitch, &QTimer::timeout")
                .unwrap();
            let fire_settling = main[timer..]
                .find("    if (host.isSettling()) {\n      layoutSwitch->start(100);")
                .unwrap()
                + timer;
            let fire_switch = main[timer..]
                .find("    mosaicSwitchLayout(\n        view, host,\n        MosaicHost::environmentReport(view.width(), view.height(), mosaicPrefersDark()));\n")
                .unwrap()
                + timer;
            assert!(fire_settling < fire_switch, "{main}");
            let report = main
                .find("  const auto report = [&view, &host, retry, layoutSwitch]")
                .unwrap();
            let settling = report + main[report..].find("if (host.isSettling()) {").unwrap();
            let queue = main
                .find("    if (!layoutSwitch->isActive()) layoutSwitch->start(0);\n")
                .unwrap();
            assert!(fire_switch < report && settling < queue, "{main}");
            // No call to the switch is left inside the report itself.
            assert_eq!(
                main.matches("mosaicSwitchLayout(").count(),
                2,
                "definition and timer:\n{main}"
            );
            // The first root is the one the window's environment selects.
            assert!(main.contains(LAYOUT_STARTUP_URL), "{main}");
            // Its definitions precede the observer, which precedes `main`.
            assert!(
                main.find("static void mosaicSwitchLayout").unwrap()
                    < main.find("static void mosaicObserveEnvironment").unwrap()
            );
        }

        let strict = project(true, vec![touch()]).main_cpp;
        // The strict shell mounts every root with the runtime's checked props.
        assert!(
            strict.contains("  auto properties = host.propsRequired();\n"),
            "{strict}"
        );
        assert!(
            strict.contains(
                "    mosaicMountLayout(view, mosaicLayoutUrl(MosaicHost::environmentReport(view.width(), view.height(), mosaicPrefersDark())),\n                      mosaicLayoutProps(view, mosaicHost));\n"
            ),
            "{strict}"
        );
        assert!(!strict.contains("const QUrl url("), "{strict}");

        let sample = project(false, vec![touch()]).main_cpp;
        // The sample shell carries each slot's value to the next root.
        assert!(
            sample.contains(concat!(
                "  const QStringList slotProperties{\n",
                "      QStringLiteral(\"label\"),\n",
                "      QStringLiteral(\"count\"),\n",
                "  };\n",
            )),
            "{sample}"
        );
        assert!(
            sample.contains("root->property(name.toUtf8().constData())"),
            "{sample}"
        );
        // Its selector needs no host and sits outside the guard; mounting
        // and switching need one and sit inside it. Without a host it opens
        // the default layout.
        let guard = sample.find("#if MOSAIC_HAS_HOST\n#include <QDebug>").unwrap();
        assert!(sample.find("struct MosaicLayoutRule").unwrap() < guard);
        assert!(guard < sample.find("static QVariantMap mosaicLayoutProps").unwrap());
        assert!(sample.contains(&format!(
            "#if MOSAIC_HAS_HOST\n  const QUrl url({LAYOUT_STARTUP_URL});\n#else\n  const QUrl url(QStringLiteral(\"qrc:/qt/qml/Mosaic/Card/Card.qml\"));\n#endif\n"
        )));
    }

    #[test]
    fn rules_keep_their_order_and_an_unconditional_rule_always_holds() {
        let main = project(
            false,
            vec![
                choice(
                    "compact",
                    &[("sizeClass", "compact"), ("orientation", "portrait")],
                ),
                choice("wide", &[]),
            ],
        )
        .main_cpp;
        assert!(
            main.contains(concat!(
                "      {\"compact\", \"qrc:/qt/qml/Mosaic/Card/Card.compact.qml\", {{\"sizeClass\", \"compact\"}, {\"orientation\", \"portrait\"}}},\n",
                "      {\"wide\", \"qrc:/qt/qml/Mosaic/Card/Card.wide.qml\", {}},\n",
            )),
            "{main}"
        );
    }

    /// A QML root refuses an initial property it does not declare, so the
    /// table models go only to roots whose layouts hold a table, and the
    /// shell allocates enough for whichever is showing.
    #[test]
    fn table_models_go_only_to_the_roots_that_take_them() {
        let mut tables = touch();
        tables.native_table_models = 2;
        for require_runtime in [false, true] {
            let main = build_main_cpp(
                "Card",
                "Mosaic.Card",
                &[],
                0,
                require_runtime,
                &HashMap::new(),
                std::slice::from_ref(&tables),
            );
            assert!(main.contains("class MosaicTableModel final"), "{main}");
            assert!(main.contains("index < 2; ++index"), "{main}");
            assert!(
                main.contains(
                    "view.setProperty(\"mosaicNativeTableModels\", mosaicNativeTableModels);\n"
                ),
                "{main}"
            );
            assert!(
                main.contains(
                    "  return source == QUrl(QStringLiteral(\"qrc:/qt/qml/Mosaic/Card/Card.touch.qml\"));\n"
                ),
                "only the touch root takes them:\n{main}"
            );
            assert!(
                main.contains("  if (mosaicLayoutTakesTableModels(source)) {\n"),
                "{main}"
            );
            assert!(main.contains("#include \"main.moc\""), "{main}");
        }
        let sample = build_main_cpp(
            "Card",
            "Mosaic.Card",
            &[],
            1,
            false,
            &HashMap::new(),
            std::slice::from_ref(&tables),
        );
        assert!(
            sample.contains("index < 2; ++index"),
            "the larger count wins:\n{sample}"
        );
        assert!(
            sample.contains(concat!(
                "  if (mosaicLayoutTakesTableModels(url)) {\n",
                "    initialProperties.insert(QStringLiteral(\"mosaicNativeTableModels\"), mosaicNativeTableModels);\n",
                "  }\n",
            )),
            "{sample}"
        );
        assert!(
            sample.contains(concat!(
                "  return source == QUrl(QStringLiteral(\"qrc:/qt/qml/Mosaic/Card/Card.qml\"))\n",
                "      || source == QUrl(QStringLiteral(\"qrc:/qt/qml/Mosaic/Card/Card.touch.qml\"));\n",
            )),
            "{sample}"
        );
        // No tables anywhere: no table code at all.
        let plain = project(false, vec![touch()]).main_cpp;
        assert!(!plain.contains("mosaicNativeTableModels"), "{plain}");
        assert!(!plain.contains("mosaicLayoutTakesTableModels"), "{plain}");
    }

    /// A package without variants gets exactly the project it always had:
    /// take the variant project, remove what ENV2/ENV3 add, and the two are
    /// equal byte for byte -- so variants add only the selector, and the
    /// empty case adds nothing. (What is removed is pinned by the tests
    /// above.)
    #[test]
    fn without_variants_the_project_is_the_variant_project_minus_the_selector() {
        for require_runtime in [false, true] {
            let plain = project(require_runtime, vec![]);
            let chosen = project(require_runtime, vec![touch()]);
            assert!(!plain.main_cpp.contains("Layout"), "{}", plain.main_cpp);
            assert!(
                !plain.cmake_lists.contains("Card.touch"),
                "{}",
                plain.cmake_lists
            );

            // CMakeLists.txt and qmldir: one appended section each.
            let section = chosen.cmake_lists.find("\n# UI48 ENV2 (§7.10)").unwrap();
            assert_eq!(chosen.cmake_lists[..section], plain.cmake_lists);
            assert_eq!(
                chosen
                    .qmldir
                    .replacen("CardTouch 1.0 Card.touch.qml\n", "", 1),
                plain.qmldir
            );
            assert_eq!(chosen.readme, plain.readme);

            // main.cpp: the selector, the mount block, the observer's switch
            // and the first mount.
            let main = &chosen.main_cpp;
            let selector = main
                .find("#include <QStringList>\n#include <QVariantMap>\n#include <exception>")
                .unwrap();
            let observer = main
                .find("// UI48 ENV4 (§7.6): report the window's environment now")
                .unwrap();
            let stripped = if require_runtime {
                // Both blocks sit together, between the colour-scheme helper
                // and the observer.
                format!("{}{}", &main[..selector], &main[observer..])
            } else {
                // The selector sits before the host guard, the mount block
                // inside it.
                let mount = main
                    .find("// UI48 ENV3 (§7.10): the props a newly mounted root")
                    .unwrap();
                let guard = main.find("#if MOSAIC_HAS_HOST\n#include <QDebug>").unwrap();
                format!(
                    "{}{}{}",
                    &main[..selector],
                    &main[guard..mount],
                    &main[observer..]
                )
            };
            assert_eq!(
                restore_plain_startup(&stripped, require_runtime),
                plain.main_cpp,
                "require_runtime = {require_runtime}"
            );
        }
    }

    /// Undo the observer's switch and the first mount: what remains of a
    /// variant shell once its selector and mount block are cut out.
    fn restore_plain_startup(stripped: &str, require_runtime: bool) -> String {
        let observer = stripped
            .replacen(
                concat!(
                    "  // UI48 ENV3 (§7.10): the layout switch, deferred to the event loop and\n",
                    "  // coalesced -- never inside the signal that noticed the change, because\n",
                    "  // swapping the view's source deletes the root that may be on the stack.\n",
                    "  auto *layoutSwitch = new QTimer(&host);\n",
                    "  layoutSwitch->setSingleShot(true);\n",
                    "  QObject::connect(layoutSwitch, &QTimer::timeout, &host, [&view, &host, layoutSwitch]() {\n",
                    "    if (host.isSettling()) {\n",
                    "      layoutSwitch->start(100);\n",
                    "      return;\n",
                    "    }\n",
                    "    mosaicSwitchLayout(\n",
                    "        view, host,\n",
                    "        MosaicHost::environmentReport(view.width(), view.height(), mosaicPrefersDark()));\n",
                    "  });\n",
                    "  const auto report = [&view, &host, retry, layoutSwitch]() {\n",
                ),
                "  const auto report = [&view, &host, retry]() {\n",
                1,
            )
            .replacen(
                concat!(
                    "    // UI48 ENV3 (§7.10): show the layout this environment selects, once the\n",
                    "    // event loop is back.\n",
                    "    if (!layoutSwitch->isActive()) layoutSwitch->start(0);\n",
                ),
                "",
                1,
            );
        if require_runtime {
            observer.replacen(
                concat!(
                    "    // UI48 ENV3 (§7.10): the layout the window's environment selects.\n",
                    "    mosaicMountLayout(view, mosaicLayoutUrl(MosaicHost::environmentReport(view.width(), view.height(), mosaicPrefersDark())),\n",
                    "                      mosaicLayoutProps(view, mosaicHost));\n",
                ),
                concat!(
                    "    auto initialProperties = mosaicHost.propsRequired();\n",
                    "    initialProperties.insert(QStringLiteral(\"mosaicHost\"), QVariant::fromValue(static_cast<QObject *>(&mosaicHost)));\n",
                    "    view.setInitialProperties(initialProperties);\n",
                    "    const QUrl url(QStringLiteral(\"qrc:/qt/qml/Mosaic/Card/Card.qml\"));\n",
                    "    view.setSource(url);\n",
                ),
                1,
            )
        } else {
            observer.replacen(
                concat!(
                    "  // UI48 ENV3 (§7.10): the layout the window's environment selects. Without\n",
                    "  // the host there is no environment to read, so the default layout.\n",
                    "#if MOSAIC_HAS_HOST\n",
                    "  const QUrl url(mosaicLayoutUrl(MosaicHost::environmentReport(view.width(), view.height(), mosaicPrefersDark())));\n",
                    "#else\n",
                    "  const QUrl url(QStringLiteral(\"qrc:/qt/qml/Mosaic/Card/Card.qml\"));\n",
                    "#endif\n",
                ),
                concat!(
                    "  // Load the Item component into a visible Qt Quick view from the\n",
                    "  // embedded module. The qrc:// path is set up by qt_add_qml_module in\n",
                    "  // CMakeLists.txt; the module URI is Mosaic.Card, so the\n",
                    "  // component resolves at qrc:/qt/qml/Mosaic/Card/Card.qml.\n",
                    "  const QUrl url(QStringLiteral(\"qrc:/qt/qml/Mosaic/Card/Card.qml\"));\n",
                ),
                1,
            )
        }
    }

    /// Every class or struct either generated `main.cpp` declares at file
    /// scope is reserved, so a new public name there cannot silently become
    /// a type a variant may take.
    #[test]
    fn every_class_the_shell_declares_is_reserved() {
        let mut tables = touch();
        tables.native_table_models = 1;
        for require_runtime in [false, true] {
            let main = build_main_cpp(
                "Card",
                "Mosaic.Card",
                &[],
                1,
                require_runtime,
                &HashMap::new(),
                std::slice::from_ref(&tables),
            );
            let mut declared = 0;
            for line in main.lines() {
                let Some(rest) = ["class ", "struct "]
                    .iter()
                    .find_map(|keyword| line.strip_prefix(keyword))
                else {
                    continue;
                };
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                assert!(SHELL_RESERVED_NAMES.contains(&name.as_str()), "{name}");
                declared += 1;
            }
            assert_eq!(
                declared, 2,
                "MosaicTableModel and MosaicLayoutRule:\n{main}"
            );
        }
    }
}

/// UI21 §2.2: the component root binds to the window, `flex-grow` fills a
/// layout's main axis, an axis-pinned `HostScroll` fills its cross axis, and
/// a rendered part whose `flex-grow` nothing consumed is reported.
///
/// The runtime half of this contract -- that the bound shell really does
/// scroll -- is measured by `code/scripts/qt-column-shell-scroll-render-check.qml`
/// against the `host-scroll-column-shell` fixture in CI; these tests pin the
/// emitted text that measurement depends on.
#[cfg(test)]
mod layout_growth_tests {
    use super::*;

    /// Compile a component from source, the way `mosaic-compile` does.
    fn compile(mil: &str, mll: &str, msl: &str) -> (MosmodelComponent, LayoutDef, StyleDef) {
        let model = mosmodel_compiler::compile(mil).expect("mil");
        let layout = moslayout_compiler::compile(mll, Some(&model.descriptor_json)).expect("mll");
        let style = mosstyle_compiler::compile(msl, Some(&layout.part_map_json))
            .expect("msl")
            .def;
        (model.component, layout.def, style)
    }

    fn qml(mll: &str, msl: &str) -> String {
        let (model, layout, style) = compile("component X { slot title : text ; }", mll, msl);
        from_pipeline(&model, &layout, &style).expect("emit").output
    }

    /// The `(part, property)` pairs the drop report names.
    fn dropped(mll: &str, msl: &str) -> Vec<(String, String)> {
        let (model, layout, style) = compile("component X { slot title : text ; }", mll, msl);
        dropped_style_properties(&model, &layout, &style)
            .into_iter()
            .map(|d| (d.part, d.name))
            .collect()
    }

    /// The block QML opened for the first line containing `opening`, up to
    /// its closing brace -- so an assertion about a line is an assertion
    /// about ONE element, not the whole file.
    fn block<'a>(qml: &'a str, opening: &str) -> &'a str {
        let start = qml
            .find(opening)
            .unwrap_or_else(|| panic!("{opening}:\n{qml}"));
        let line_start = qml[..start].rfind('\n').map_or(0, |i| i + 1);
        let indent = &qml[line_start..start];
        let close = format!("\n{indent}}}\n");
        let end = qml[start..].find(&close).expect("closing brace") + start + close.len();
        &qml[line_start..end]
    }

    /// The property lines that belong to the block itself, one level in.
    fn own_lines(block: &str) -> Vec<&str> {
        let first = block.lines().next().unwrap();
        let indent = first.len() - first.trim_start().len();
        let own = " ".repeat(indent + 4);
        block
            .lines()
            .filter_map(|line| line.strip_prefix(own.as_str()))
            .filter(|line| !line.starts_with(' '))
            .collect()
    }

    /// The window binding the CHILD of the root `Item` carries.
    fn root_item_lines(qml: &str) -> Vec<&str> {
        own_lines(block(qml, "Item {\n    id: mosaicRoot"))
    }

    #[test]
    fn a_column_root_binds_its_width_and_keeps_its_content_height_without_a_grower() {
        let out = qml(
            "layout X { Column { Text ( content : \"a\" ) Text ( content : \"b\" ) } }",
            "style X { }",
        );
        let root = own_lines(block(&out, "    ColumnLayout {"));
        assert!(root.contains(&"id: mosaicLayoutRoot"), "{out}");
        assert!(root.contains(&"anchors.left: parent.left"), "{out}");
        assert!(root.contains(&"anchors.right: parent.right"), "{out}");
        // No grower: binding the height would let Qt spread the two Texts
        // across the window instead of packing them at the top.
        assert!(!root.iter().any(|l| l.starts_with("anchors.top")), "{out}");
        assert!(!root.contains(&"anchors.fill: parent"), "{out}");

        let item = root_item_lines(&out);
        assert!(
            item.contains(&"implicitWidth: mosaicLayoutRoot.implicitWidth"),
            "{out}"
        );
        assert!(
            item.contains(&"implicitHeight: mosaicLayoutRoot.implicitHeight"),
            "{out}"
        );
        assert!(!item.iter().any(|l| l.contains("childrenRect")), "{out}");
    }

    #[test]
    fn a_column_root_with_a_growing_child_fills_the_window() {
        let out = qml(
            "layout X { Column { Text ( content : \"head\" ) HostScroll [ body ] { Column { Text ( content : \"x\" ) } } } }",
            "style X { part body { flex-grow : 1 ; } }",
        );
        let root = own_lines(block(&out, "    ColumnLayout {"));
        assert!(root.contains(&"anchors.fill: parent"), "{out}");
        let scroll = own_lines(block(&out, "        ScrollView {"));
        assert!(scroll.contains(&"Layout.fillHeight: true"), "{out}");
        assert!(scroll.contains(&"Layout.fillWidth: true"), "{out}");
    }

    /// The EN-6 shape: a padded, painted shell. The wrapper binds to the
    /// root, the content layout binds to the wrapper inset by the padding,
    /// and both size from the content's implicit size, never its geometry.
    #[test]
    fn a_padded_column_root_binds_the_wrapper_and_its_content() {
        let out = qml(
            "layout X { Column [ shell ] { Text ( content : slot: title ) HostScroll [ body ] { Column { Text ( content : \"x\" ) } } } }",
            "style X { part shell { padding : 24 ; background : #f8fafc ; } part body { flex-grow : 1 ; } }",
        );
        let wrapper = own_lines(block(&out, "    Rectangle {"));
        assert!(wrapper.contains(&"id: mosaicLayoutRoot"), "{out}");
        assert!(wrapper.contains(&"anchors.fill: parent"), "{out}");
        assert!(
            wrapper.contains(&"implicitHeight: mosaicLayoutRootContent.implicitHeight + 24 + 24"),
            "{out}"
        );
        assert!(!wrapper.iter().any(|l| l.contains("childrenRect")), "{out}");

        let content = own_lines(block(&out, "        ColumnLayout {"));
        assert!(content.contains(&"id: mosaicLayoutRootContent"), "{out}");
        for line in [
            "anchors.fill: parent",
            "anchors.leftMargin: 24",
            "anchors.topMargin: 24",
            "anchors.rightMargin: 24",
            "anchors.bottomMargin: 24",
        ] {
            assert!(content.contains(&line), "{line}:\n{out}");
        }
        assert!(
            !content
                .iter()
                .any(|l| l.starts_with("x:") || l.starts_with("y:")),
            "{out}"
        );
    }

    #[test]
    fn a_row_root_never_binds_its_height() {
        // RowLayout centres its children vertically; a window-tall row
        // would move them to the window's middle.
        let still = qml(
            "layout X { Row { Text ( content : \"a\" ) } }",
            "style X { }",
        );
        let root = own_lines(block(&still, "    RowLayout {"));
        assert!(root.contains(&"id: mosaicLayoutRoot"), "{still}");
        assert!(!root.iter().any(|l| l.starts_with("anchors.")), "{still}");

        let grows = qml(
            "layout X { Row { Text [ a ] ( content : \"a\" ) Text ( content : \"b\" ) } }",
            "style X { part a { flex-grow : 1 ; } }",
        );
        let root = own_lines(block(&grows, "    RowLayout {"));
        assert!(root.contains(&"anchors.left: parent.left"), "{grows}");
        assert!(root.contains(&"anchors.right: parent.right"), "{grows}");
        assert!(
            !root
                .iter()
                .any(|l| l.starts_with("anchors.top") || l.starts_with("anchors.fill")),
            "{grows}"
        );
    }

    #[test]
    fn an_authored_size_elevation_or_other_root_tag_is_left_unbound() {
        // An authored width is the author's: only the unauthored axis binds.
        let sized = qml(
            "layout X { Column [ shell ] { Text ( content : \"a\" ) Box [ grow ] { } } }",
            "style X { part shell { width : 300 ; } part grow { flex-grow : 1 ; } }",
        );
        let root = own_lines(block(&sized, "    ColumnLayout {"));
        assert!(root.contains(&"anchors.top: parent.top"), "{sized}");
        assert!(
            !root.iter().any(|l| l.starts_with("anchors.left")),
            "{sized}"
        );

        // An elevated root keeps its MultiEffect wrapper and its old shape.
        let raised = qml(
            "layout X { Column [ shell ] { Text ( content : \"a\" ) } }",
            "style X { part shell { elevation : raised ; background : #ffffff ; } }",
        );
        assert!(!raised.contains("mosaicLayoutRoot"), "{raised}");
        assert!(
            raised.contains("    implicitWidth: childrenRect.x + childrenRect.width"),
            "{raised}"
        );

        // Only Row and Column bind.
        let boxed = qml(
            "layout X { Box { Text ( content : \"a\" ) } }",
            "style X { }",
        );
        assert!(!boxed.contains("mosaicLayoutRoot"), "{boxed}");
    }

    /// A nested Column is not the root: it neither binds nor gets an id.
    #[test]
    fn only_the_root_layout_binds() {
        let out = qml(
            "layout X { Column { Column { Text ( content : \"a\" ) } } }",
            "style X { }",
        );
        assert_eq!(out.matches("mosaicLayoutRoot").count(), 3, "{out}");
        let inner = own_lines(block(&out, "        ColumnLayout {"));
        assert!(
            !inner
                .iter()
                .any(|l| l.starts_with("anchors.") || l.starts_with("id:")),
            "{out}"
        );
    }

    #[test]
    fn flex_grow_lowers_to_the_main_axis_fill() {
        let column = qml(
            "layout X { Box { Column { Text [ a ] ( content : \"a\" ) } Row { Text [ b ] ( content : \"b\" ) } } }",
            "style X { part a { flex-grow : 1 ; } part b { flex-grow : 2 ; } }",
        );
        let text_a = own_lines(block(
            &column,
            "            Text {\n                Layout.fillHeight",
        ));
        assert!(text_a.contains(&"text: \"a\""), "{column}");
        let text_b = own_lines(block(
            &column,
            "            Text {\n                Layout.fillWidth",
        ));
        assert!(text_b.contains(&"text: \"b\""), "{column}");
        assert!(dropped(
            "layout X { Box { Column { Text [ a ] ( content : \"a\" ) } Row { Text [ b ] ( content : \"b\" ) } } }",
            "style X { part a { flex-grow : 1 ; } part b { flex-grow : 2 ; } }",
        )
        .is_empty());
    }

    #[test]
    fn zero_negative_and_unequal_flex_grow() {
        let mll = "layout X { Column { Text [ zero ] ( content : \"z\" ) Text [ neg ] ( content : \"n\" ) } }";
        let msl = "style X { part zero { flex-grow : 0 ; } part neg { flex-grow : \"-1\" ; } }";
        let out = qml(mll, msl);
        assert!(!out.contains("Layout.fillHeight"), "{out}");
        // `0` is Qt's default and so consumed; `-1` has no lowering.
        assert_eq!(
            dropped(mll, msl),
            vec![("neg".to_string(), "flex-grow".to_string())]
        );

        // Both fill, but Qt splits the surplus equally, so the 1:2 ratio
        // is lost and both stay reported.
        let mll = "layout X { Column { Text [ one ] ( content : \"1\" ) Text [ two ] ( content : \"2\" ) } }";
        let msl = "style X { part one { flex-grow : 1 ; } part two { flex-grow : 2 ; } }";
        assert_eq!(qml(mll, msl).matches("Layout.fillHeight: true").count(), 2);
        assert_eq!(
            dropped(mll, msl),
            vec![
                ("one".to_string(), "flex-grow".to_string()),
                ("two".to_string(), "flex-grow".to_string()),
            ]
        );
    }

    #[test]
    fn a_child_that_already_fills_is_not_given_the_line_twice() {
        // `width: 100%` already lowers to Layout.fillWidth on a Text; a
        // second assignment would fail to load ("Property value set
        // multiple times").
        let mll = "layout X { Row { Text [ name ] ( content : \"n\" ) } }";
        let msl = "style X { part name { width : 100% ; flex-grow : 1 ; } }";
        let out = qml(mll, msl);
        assert_eq!(out.matches("Layout.fillWidth: true").count(), 1, "{out}");
        assert!(dropped(mll, msl)
            .iter()
            .all(|(_, name)| name != "flex-grow"));
    }

    #[test]
    fn flex_grow_inside_a_conditional_is_not_lowered_and_stays_reported() {
        // The `If` lowers to a Loader; the Loader, not the Text, is the
        // layout's child, so a fill on the Text would be inert.
        let mll =
            "layout X { Column { If ( when: slot: title ) { Text [ t ] ( content : \"t\" ) } } }";
        let msl = "style X { part t { flex-grow : 1 ; color : #111111 ; } }";
        assert!(!qml(mll, msl).contains("Layout.fillHeight"));
        assert!(dropped(mll, msl).contains(&("t".to_string(), "flex-grow".to_string())));
    }

    #[test]
    fn an_axis_pinned_host_scroll_fills_its_cross_axis_only() {
        let vertical_in_column = qml(
            "layout X { Box { Column { HostScroll { Text ( content : \"a\" ) } } } }",
            "style X { }",
        );
        let scroll = own_lines(block(&vertical_in_column, "ScrollView {"));
        assert!(
            scroll.contains(&"Layout.fillWidth: true"),
            "{vertical_in_column}"
        );
        assert!(
            !scroll.contains(&"Layout.fillHeight: true"),
            "{vertical_in_column}"
        );

        let horizontal_in_row = qml(
            "layout X { Box { Row { HostScroll ( axis : horizontal ) { Text ( content : \"a\" ) } } } }",
            "style X { }",
        );
        let scroll = own_lines(block(&horizontal_in_row, "ScrollView {"));
        assert!(
            scroll.contains(&"Layout.fillHeight: true"),
            "{horizontal_in_row}"
        );

        // Pinned along the column's MAIN axis: filling would swallow the
        // column's height (#16949), so nothing is added.
        let horizontal_in_column = qml(
            "layout X { Box { Column { HostScroll ( axis : horizontal ) { Text ( content : \"a\" ) } } } }",
            "style X { }",
        );
        let scroll = own_lines(block(&horizontal_in_column, "ScrollView {"));
        assert!(
            !scroll.iter().any(|l| l.starts_with("Layout.fill")),
            "{horizontal_in_column}"
        );
    }

    /// Rule 5: a rendered part whose lowering asks about nothing used to be
    /// skipped whole, which is how Engram's `content-scroll { flex-grow: 1 }`
    /// went unreported. A parent-owned `flex-grow` is now reported from it,
    /// while its own properties still wait for the broader pass.
    #[test]
    fn a_part_with_only_flex_grow_is_reported_when_dropped() {
        let under_box = dropped(
            "layout X { Box { HostScroll [ s ] { Text ( content : \"a\" ) } } }",
            "style X { part s { flex-grow : 1 ; } }",
        );
        assert_eq!(under_box, vec![("s".to_string(), "flex-grow".to_string())]);

        let under_column = dropped(
            "layout X { Column { HostScroll [ s ] { Text ( content : \"a\" ) } } }",
            "style X { part s { flex-grow : 1 ; } }",
        );
        assert!(under_column.is_empty(), "{under_column:?}");

        // Deliberately narrow: a never-asked part's OWN properties are not
        // reported yet (see PARENT_OWNED_PROPERTIES).
        let own_property = dropped(
            "layout X { Box { HostScroll [ s ] { Text ( content : \"a\" ) } } }",
            "style X { part s { padding : 8 ; } }",
        );
        assert!(own_property.is_empty(), "{own_property:?}");
    }

    /// The fixture CI measures, emitted exactly as CI emits it.
    #[test]
    fn the_column_shell_fixture_emits_a_bounded_scroll() {
        let (model, layout, style) = compile(
            include_str!("../fixtures/host-scroll-column-shell/src/Shell.mil"),
            include_str!("../fixtures/host-scroll-column-shell/src/Shell.mll"),
            include_str!("../fixtures/host-scroll-column-shell/src/Shell.msl"),
        );
        let out = from_pipeline(&model, &layout, &style).expect("emit").output;
        let wrapper = own_lines(block(&out, "    Rectangle {"));
        assert!(wrapper.contains(&"anchors.fill: parent"), "{out}");
        let scroll = own_lines(block(&out, "            ScrollView {"));
        assert!(scroll.contains(&"Layout.fillHeight: true"), "{out}");
        assert!(scroll.contains(&"Layout.fillWidth: true"), "{out}");
        assert!(dropped_style_properties(&model, &layout, &style).is_empty());
    }
}

/// UI21 §2.2, rules 6 and 7: the content inside a bounded `ScrollView` must
/// publish an implicit size, or the viewport has nothing to scroll.
///
/// Whether the emitted QML actually measures non-zero in Qt is checked by
/// `code/scripts/qt-column-shell-scroll-render-check.qml` against the
/// `content-sized-regions` fixture in CI. These tests pin the shape that
/// measurement depends on.
#[cfg(test)]
mod content_sizing_tests {
    use super::*;

    const MIL: &str = "component X { slot title : text ; slot flag : bool ; slot other : bool ; }";

    fn compile(mll: &str, msl: &str) -> (MosmodelComponent, LayoutDef, StyleDef) {
        let model = mosmodel_compiler::compile(MIL).expect("mil");
        let layout = moslayout_compiler::compile(mll, Some(&model.descriptor_json)).expect("mll");
        let style = mosstyle_compiler::compile(msl, Some(&layout.part_map_json))
            .expect("msl")
            .def;
        (model.component, layout.def, style)
    }

    fn qml(mll: &str, msl: &str) -> String {
        let (model, layout, style) = compile(mll, msl);
        from_pipeline(&model, &layout, &style).expect("emit").output
    }

    fn dropped(mll: &str, msl: &str) -> Vec<(String, String)> {
        let (model, layout, style) = compile(mll, msl);
        dropped_style_properties(&model, &layout, &style)
            .into_iter()
            .map(|d| (d.part, d.name))
            .collect()
    }

    /// The block opened by the first line containing `opening`, up to its
    /// closing brace.
    fn block<'a>(qml: &'a str, opening: &str) -> &'a str {
        let start = qml
            .find(opening)
            .unwrap_or_else(|| panic!("{opening}:\n{qml}"));
        let line_start = qml[..start].rfind('\n').map_or(0, |i| i + 1);
        let indent = &qml[line_start..start];
        let close = format!("\n{indent}}}\n");
        let end = qml[start..].find(&close).expect("closing brace") + start + close.len();
        &qml[line_start..end]
    }

    /// The property lines that belong to the block itself, one level in.
    fn own_lines(block: &str) -> Vec<&str> {
        let first = block.lines().next().unwrap();
        let indent = first.len() - first.trim_start().len();
        let own = " ".repeat(indent + 4);
        block
            .lines()
            .filter_map(|line| line.strip_prefix(own.as_str()))
            .filter(|line| !line.starts_with(' '))
            .collect()
    }

    // ----------------------------------------------------------------- rule 6

    /// The Engram region shape: a padded, painted `Box` around a `Column`,
    /// with no size of its own. It measures its child and insets it.
    #[test]
    fn a_padded_styled_box_takes_its_size_from_its_content() {
        let mll = "layout X { Column { Box [ region ] { Column { Text ( content : \"a\" ) Text ( content : \"b\" ) } } } }";
        let msl =
            "style X { part region { padding : 4 ; padding-top : 16 ; background : #ffffff ; } }";
        let out = qml(mll, msl);
        let rect = own_lines(block(&out, "        Rectangle {"));
        assert!(
            rect.contains(&"implicitWidth: mosaicBoxChild0.implicitWidth + 4 + 4"),
            "{out}"
        );
        assert!(
            rect.contains(&"implicitHeight: mosaicBoxChild0.implicitHeight + 16 + 4"),
            "{out}"
        );
        assert!(!rect.iter().any(|l| l.contains("childrenRect")), "{out}");

        let content = own_lines(block(&out, "            ColumnLayout {"));
        assert!(content.contains(&"id: mosaicBoxChild0"), "{out}");
        assert!(content.contains(&"x: 4"), "{out}");
        assert!(content.contains(&"y: 16"), "{out}");

        // The padding is lowered now, so a longhand is no longer a drop.
        let drops = dropped(mll, msl);
        assert!(
            !drops.contains(&("region".to_string(), "padding-top".to_string())),
            "{drops:?}"
        );
    }

    /// `padding-bottom: 0` -- every Engram region's only style -- still
    /// needs the measurement, and adds no inset.
    #[test]
    fn a_region_with_zero_padding_is_measured_without_an_inset() {
        let out = qml(
            "layout X { Column { Box [ region ] { Column { Text ( content : \"a\" ) } } } }",
            "style X { part region { padding-bottom : 0 ; } }",
        );
        let rect = own_lines(block(&out, "        Rectangle {"));
        assert!(
            rect.contains(&"implicitHeight: mosaicBoxChild0.implicitHeight + 0 + 0"),
            "{out}"
        );
        let content = own_lines(block(&out, "            ColumnLayout {"));
        assert!(
            !content
                .iter()
                .any(|l| l.starts_with("x:") || l.starts_with("y:")),
            "{out}"
        );
    }

    /// An axis the author sized keeps its size; only the open axis is
    /// measured.
    #[test]
    fn an_authored_size_wins_over_the_content() {
        let both = qml(
            "layout X { Column { Box [ swatch ] { Text ( content : \"a\" ) } } }",
            "style X { part swatch { width : 120 ; height : 40 ; background : #ffffff ; } }",
        );
        let rect = own_lines(block(&both, "        Rectangle {"));
        assert!(rect.contains(&"implicitWidth: 120"), "{both}");
        assert!(rect.contains(&"implicitHeight: 40"), "{both}");
        assert!(!rect.iter().any(|l| l.contains("mosaicBoxChild")), "{both}");

        let width_only = qml(
            "layout X { Column { Box [ swatch ] { Text ( content : \"a\" ) } } }",
            "style X { part swatch { width : 120 ; background : #ffffff ; } }",
        );
        let rect = own_lines(block(&width_only, "        Rectangle {"));
        assert!(rect.contains(&"implicitWidth: 120"), "{width_only}");
        assert!(
            rect.contains(&"implicitHeight: mosaicBoxChild0.implicitHeight + 0 + 0"),
            "{width_only}"
        );
        assert_eq!(
            rect.iter()
                .filter(|l| l.starts_with("implicitWidth:"))
                .count(),
            1,
            "{width_only}"
        );
    }

    /// The children of a Qt `Box` share its origin, so the box is as large
    /// as the largest. A text that fills the box (a styled cell's text)
    /// keeps its anchors and is not inset: its `anchors.margins` already
    /// is the padding.
    #[test]
    fn several_children_take_the_largest_and_anchored_ones_keep_their_anchors() {
        let out = qml(
            "layout X { Column { Box [ stat ] { Text ( content : \"label\" ) Text ( content : \"value\" ) } } }",
            "style X { part stat { padding : 8 ; color : #334155 ; } }",
        );
        let rect = own_lines(block(&out, "        Rectangle {"));
        assert!(
            rect.contains(
                &"implicitWidth: Math.max(mosaicBoxChild0.implicitWidth, mosaicBoxChild1.implicitWidth) + 8 + 8"
            ),
            "{out}"
        );
        let label = own_lines(block(&out, "            Text {"));
        assert!(label.contains(&"id: mosaicBoxChild0"), "{out}");
        assert!(label.contains(&"anchors.fill: parent"), "{out}");
        assert!(
            !label
                .iter()
                .any(|l| l.starts_with("x:") || l.starts_with("y:")),
            "{out}"
        );
    }

    /// A table-style cell: an `If` / `Else` body anchored to the box. Both
    /// `Loader`s are measured; only one is live, and an inactive `Loader`
    /// reports 0, so the maximum is the live branch.
    #[test]
    fn a_cell_measures_both_conditional_loaders() {
        let out = qml(
            "layout X { Column { Box [ cell ] { If ( when: slot: flag ) { Text ( content : \"on\" ) } Else { Text ( content : \"off\" ) } } } }",
            "style X { part cell { padding : 4 ; } }",
        );
        let rect = own_lines(block(&out, "        Rectangle {"));
        assert!(
            rect.contains(
                &"implicitHeight: Math.max(mosaicBoxChild0.implicitHeight, mosaicBoxChild1.implicitHeight) + 4 + 4"
            ),
            "{out}"
        );
        let loader = own_lines(block(&out, "            Loader {"));
        assert!(loader.contains(&"anchors.fill: parent"), "{out}");
        assert!(loader.contains(&"id: mosaicBoxChild0"), "{out}");
    }

    /// A styled box with no children (a swatch, a bar) has nothing to
    /// measure and is emitted as before.
    #[test]
    fn a_childless_box_gets_no_measurement() {
        let out = qml(
            "layout X { Column { Box [ bar ] { } } }",
            "style X { part bar { height : 4 ; background : #000000 ; padding : 2 ; } }",
        );
        let rect = own_lines(block(&out, "        Rectangle {"));
        assert!(!rect.iter().any(|l| l.contains("mosaicBoxChild")), "{out}");
        assert_eq!(
            rect.iter()
                .filter(|l| l.starts_with("implicitWidth"))
                .count(),
            0,
            "{out}"
        );
    }

    /// The measurement reads top-level objects by brace depth: an
    /// elevation wrapper's element shares the wrapper's indentation but is
    /// inside it. An id a child already has is reused, and a `Repeater` is
    /// neither measured nor inset.
    #[test]
    fn box_children_are_found_by_brace_depth_and_keep_their_ids() {
        // Any context works: the helper uses only its id counter.
        let signal_names = HashMap::new();
        let part_styles = PartStyleMap {
            entries: HashMap::new(),
            slot_states: HashMap::new(),
        };
        let radio_group_slugs = HashMap::new();
        let ctx = EmitCtx {
            emits: &[],
            signal_names: &signal_names,
            part_styles: &part_styles,
            col_widths_slot: None,
            enclosing_index: None,
            enclosing_item: None,
            text_style: None,
            inherited: InheritedStyle::default(),
            cell_fill_children: false,
            next_drag_id: Rc::new(Cell::new(0)),
            next_table_id: Rc::new(Cell::new(0)),
            next_elevation_id: Rc::new(Cell::new(0)),
            next_box_child_id: Rc::new(Cell::new(0)),
            radio_group_slugs: &radio_group_slugs,
        };
        let children = "    Item {
        implicitWidth: mosaicElevation0.implicitWidth
    Rectangle {
        id: mosaicElevation0
        color: \"#ffffff\"
    }
        MultiEffect {
            source: mosaicElevation0
        }
    }
    Item {
        id: mosaicDragSource0
        x: 3
    }
    Repeater {
        model: rows
    }
";
        let measured = measure_box_children(children, 1, "6", "2", &ctx);
        assert_eq!(
            measured.ids,
            vec![
                "mosaicBoxChild0".to_string(),
                "mosaicDragSource0".to_string()
            ]
        );
        // The wrapper is named and inset; the element inside it is not.
        assert!(
            measured.children_qml.starts_with(
                "    Item {\n        id: mosaicBoxChild0\n        x: 6\n        y: 2\n"
            ),
            "{}",
            measured.children_qml
        );
        assert_eq!(measured.children_qml.matches("x: 6").count(), 1);
        // The drag source keeps its own `x` and gets only the `y` inset.
        assert!(
            measured.children_qml.contains(
                "    Item {\n        y: 2\n        id: mosaicDragSource0\n        x: 3\n"
            ),
            "{}",
            measured.children_qml
        );
        // The Repeater is untouched.
        assert!(measured
            .children_qml
            .ends_with("    Repeater {\n        model: rows\n    }\n"));
    }

    // ----------------------------------------------------------------- rule 7

    /// In a `Row`, a several-child branch is a `RowLayout` with the row's
    /// spacing: CSS lays the branch's children out as the row's own.
    #[test]
    fn a_branch_in_a_row_is_a_row_layout_with_the_row_spacing() {
        let out = qml(
            "layout X { Row [ bar ] { If ( when: slot: flag ) { Text ( content : \"a\" ) Text ( content : \"b\" ) } } }",
            "style X { part bar { gap : 12 ; } }",
        );
        let body = own_lines(block(&out, "sourceComponent: Component {"));
        assert!(body.contains(&"RowLayout {"), "{out}");
        let layout = own_lines(block(&out, "            RowLayout {"));
        assert!(layout.contains(&"spacing: 12"), "{out}");
    }

    /// An unstyled `Column` keeps Qt's default spacing, and so does the
    /// body.
    #[test]
    fn a_branch_in_an_unstyled_column_keeps_the_default_spacing() {
        let out = qml(
            "layout X { Column { If ( when: slot: flag ) { Text ( content : \"a\" ) Text ( content : \"b\" ) } } }",
            "style X { }",
        );
        let layout = own_lines(block(&out, "            ColumnLayout {"));
        assert!(!layout.iter().any(|l| l.starts_with("spacing")), "{out}");
        assert!(!out.contains("        Item {\n"), "{out}");
    }

    /// TaskApp's nested view switch: a body that is one `If` / `Else` pair.
    /// Only one `Loader` is live, so the parent's spacing would only add a
    /// gap next to an empty one.
    #[test]
    fn a_lone_if_else_pair_body_has_no_spacing() {
        let out = qml(
            "layout X { Column [ shell ] { If ( when: slot: flag ) { Text ( content : \"a\" ) } Else { If ( when: slot: other ) { Text ( content : \"b\" ) } Else { Text ( content : \"c\" ) } } } }",
            "style X { part shell { gap : 14 ; } }",
        );
        let layout = own_lines(block(&out, "            ColumnLayout {"));
        assert!(layout.contains(&"spacing: 0"), "{out}");
    }

    /// In a `Stack` the walker anchors the `Loader` to the overlay and the
    /// `Loader` resizes the body, so the body keeps its `Item`.
    #[test]
    fn a_branch_in_a_stack_stays_an_item() {
        let out = qml(
            "layout X { Stack { If ( when: slot: flag ) { Text ( content : \"a\" ) Text ( content : \"b\" ) } } }",
            "style X { }",
        );
        assert!(
            out.contains("sourceComponent: Component {\n                Item {\n"),
            "{out}"
        );
    }

    /// No fill reaches through a `Loader` (rule 3): the body is sized to
    /// its content, so a `flex-grow` inside it has nothing to grow into and
    /// stays in the report, as it does in a single-child body.
    #[test]
    fn flex_grow_inside_a_multi_child_branch_is_not_lowered() {
        let mll = "layout X { Column { If ( when: slot: flag ) { Text [ grow ] ( content : \"a\" ) Text ( content : \"b\" ) } } }";
        let msl = "style X { part grow { flex-grow : 1 ; } }";
        let out = qml(mll, msl);
        assert!(!out.contains("Layout.fillHeight"), "{out}");
        assert!(
            dropped(mll, msl).contains(&("grow".to_string(), "flex-grow".to_string())),
            "{out}"
        );
    }

    /// The fixture CI measures, emitted exactly as CI emits it: the region
    /// and the live `Else` body both publish an implicit size, and the
    /// fixture drops nothing, which CI's `jq` gate also requires.
    #[test]
    fn the_content_sized_regions_fixture_measures_its_region_and_branch() {
        let model = mosmodel_compiler::compile(include_str!(
            "../fixtures/content-sized-regions/src/Shell.mil"
        ))
        .expect("mil");
        let layout = moslayout_compiler::compile(
            include_str!("../fixtures/content-sized-regions/src/Shell.mll"),
            Some(&model.descriptor_json),
        )
        .expect("mll");
        let style = mosstyle_compiler::compile(
            include_str!("../fixtures/content-sized-regions/src/Shell.msl"),
            Some(&layout.part_map_json),
        )
        .expect("msl")
        .def;
        let out = from_pipeline(&model.component, &layout.def, &style)
            .expect("emit")
            .output;
        let region = own_lines(block(&out, "                    Rectangle {"));
        assert!(
            region.contains(&"implicitHeight: mosaicBoxChild0.implicitHeight + 16 + 16"),
            "{out}"
        );
        assert!(
            out.contains("active: !compact\n                        sourceComponent: Component {\n                            ColumnLayout {\n                                spacing: 8\n"),
            "{out}"
        );
        assert!(dropped_style_properties(&model.component, &layout.def, &style).is_empty());
    }

    /// A layout child never anchors: a styled cell's text fill stops at a
    /// multi-child body, while its colour still arrives.
    #[test]
    fn a_cell_text_inside_a_multi_child_branch_does_not_anchor() {
        let out = qml(
            "layout X { Column { Box [ cell ] { If ( when: slot: flag ) { Text ( content : \"a\" ) Text ( content : \"b\" ) } } } }",
            "style X { part cell { padding : 4 ; color : #ff0000 ; } }",
        );
        let body = block(&out, "sourceComponent: Component {");
        assert!(!body.contains("anchors.fill"), "{out}");
        assert!(body.contains("color: \"#ff0000\""), "{out}");
    }
}

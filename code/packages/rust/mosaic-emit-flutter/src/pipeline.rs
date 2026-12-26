//! # mosaic-emit-flutter pipeline — three-IR → Dart `StatelessWidget`
//!
//! Drives the moslayout tree through a Dart-source builder, producing
//! a `.dart` file ready to drop into a Flutter `lib/` directory. The
//! shape mirrors `mosaic-emit-react`'s functional-component output as
//! closely as Flutter's widget model allows — every primitive that
//! lowers to a React JSX element has a near-1-for-1 Flutter widget
//! counterpart.
//!
//! ## Primitive lowering table
//!
//! | moslayout primitive  | Flutter widget                                      |
//! |---|---|
//! | `Box`                | `Container`                                         |
//! | `Row`                | `Row(children: [...])`                              |
//! | `Column`             | `Column(children: [...])`                           |
//! | `Stack`              | `Stack(children: [...])`                            |
//! | `Text`               | `Text("...")`                                       |
//! | `Image`              | `Image.network(...)`                                |
//! | `Spacer`             | `SizedBox(width: N, height: N)`                     |
//! | `Divider`            | `Divider()`                                         |
//! | `Icon`               | `Icon(Icons.<name>)`                                |
//! | `HostInput`          | `TextField(...)` with a backing `TextEditingController` |
//! | `HostButton`         | `ElevatedButton(onPressed: ..., child: Text(...))`  |
//! | `HostScroll`         | `SingleChildScrollView(child: ...)`                 |
//! | `HostNavigationSplit` | `LayoutBuilder` + regular `Row` / compact `Drawer` |
//! | `HostDialog`         | `_MosaicDialogHost(open: ..., builder: (context) => AlertDialog(...))` — see below |
//! | `HostCheckbox`       | `Checkbox(value: ..., onChanged: ...)`              |
//! | `HostRadio`          | `Radio<String>(value: ..., groupValue: ..., onChanged: ...)` |
//! | `HostTable`          | `DataTable(columns: [...], rows: [...])`            |
//! | `HostDraggable`      | native `Draggable<_MosaicDragData>` + keyboard/semantics controller |
//! | `HostDropTarget`     | native `DragTarget<_MosaicDragData>` + scoped target registry |
//! | `HostLink`           | `InkWell(onTap: () => launchUrl(...), child: Text(...))` (UI29-4) |
//! | `HostTooltip`        | `Tooltip(message: ..., child: ...)` (UI29-4)        |
//! | `HostNumberInput`    | `TextField(keyboardType: TextInputType.number, ...)` (UI29-4) |
//! | `If` / `Else`        | Dart `if ... else ...` expression in widget tree    |
//! | `For`                | Spread `...list.map((x) => Widget(x))`              |
//!
//! ## HostDialog — anchor + imperative route
//!
//! A Flutter dialog is a route pushed on a `Navigator`, not a widget in
//! the tree. Each `HostDialog` lowers to `_MosaicDialogHost`, a private
//! zero-size `StatefulWidget` written once per file that watches `open`
//! and pushes or removes a `DialogRoute` (UI29-1 §3.3) -- the same anchor
//! idea as `mosaic-emit-swiftui`'s `Color.clear`. It never calls
//! `showDialog`, whose desktop windowing path breaks macOS AOT builds.
//!
//! ## What is NOT in this first cut
//!
//! - **Complete per-part style parity.** Common container paint and sizing
//!   properties, explicit `state-when-*` predicates, and UI49 `one-of`
//!   slot-owned states lower today. Less common CSS-shaped properties still
//!   remain intentionally best-effort rather than pretending Flutter has a
//!   one-to-one CSS surface.
//! - **Theme integration.** Generated widgets ignore
//!   `Theme.of(context)`. Hosts that want themed colours should
//!   wrap the generated widget in a `Theme(...)` override. A
//!   follow-up PR will plumb `Theme.of` reads through the style
//!   expression layer.
//! - **`mosaic-pkg-grid` and other userland packages.** Component
//!   references (PascalCase tags that aren't kernel primitives)
//!   currently emit a Dart `Container(child: Text("TODO: …"))`
//!   placeholder so the output type-checks. The package-resolver
//!   integration is a follow-up.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use moslayout_compiler::{LayoutDef, LayoutNode, LayoutProp, LayoutPropValue, ScrollAxis};
use mosmodel_compiler::{
    EmitDecl, EmitPayloadType, ListInnerType, MosmodelComponent, SlotDecl, SlotDefault, SlotType,
};
#[cfg(test)]
use mosstyle_compiler::PartStyle;
use mosstyle_compiler::{StyleDef, StyleProp};

// =====================================================================
// Public types — mirrors the other six backends' shapes.
// =====================================================================

/// The result of compiling a three-file pipeline triple to a Dart
/// `StatelessWidget` source.
///
/// Same shape as the other backends' `PipelineEmitResult` so the
/// `mosaic-compile` CLI and `mosaic-package-artifact-builder` can
/// dispatch uniformly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineEmitResult {
    /// The complete Dart source — imports + event union + widget class.
    pub output: String,
    /// The component's PascalCase name (matches the source `.mil`).
    /// Used as the Dart class name and as the `<Component>Event` base
    /// class name. Unprefixed.
    pub component_name: String,
}

#[cfg(test)]
mod letter_spacing_tests {
    use super::*;

    #[test]
    fn css_em_tracking_lowers_to_flutter_logical_pixels() {
        let props = HashMap::from([
            ("font-size".to_string(), "11px".to_string()),
            ("letter-spacing".to_string(), "0.07em".to_string()),
        ]);

        assert_eq!(flutter_letter_spacing(&props), Some(0.77));
        assert_eq!(
            flutter_letter_spacing(&HashMap::from([(
                "letter-spacing".to_string(),
                "1px".to_string()
            )])),
            None
        );
    }
}

/// Errors the Flutter pipeline emitter can return. Same shape as the
/// other backends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipelineEmitError {
    ComponentNameMismatch {
        mosmodel: String,
        moslayout: String,
    },
    InvalidFontSize(String),
    UnsafeSlotName(String),
    UnsafeEmitName(String),
    UnknownPrimitive(String),
    /// #13052: a `HostLink.href` literal uses an explicit URI scheme
    /// outside the `http`/`https`/`mailto` allowlist, checked when
    /// `external` is not `false` (the path a real `launchUrl` call
    /// will eventually use -- currently still a `/* TODO: launchUrl(...)
    /// */` comment, but this is checked preventatively ahead of that
    /// landing rather than waiting for it to become a live gap).
    UnsafeUriScheme(String),
}

impl std::fmt::Display for PipelineEmitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PipelineEmitError::ComponentNameMismatch {
                mosmodel,
                moslayout,
            } => write!(
                f,
                "component name mismatch: mosmodel says '{mosmodel}', moslayout says '{moslayout}'"
            ),
            PipelineEmitError::InvalidFontSize(reason) => write!(f, "invalid font-size: {reason}"),
            PipelineEmitError::UnsafeSlotName(n) => {
                write!(f, "unsafe slot name '{n}' (post camelCase conversion)")
            }
            PipelineEmitError::UnsafeEmitName(n) => {
                write!(f, "unsafe emit name '{n}' (post conversion)")
            }
            PipelineEmitError::UnknownPrimitive(t) => write!(
                f,
                "moslayout primitive '{t}' is not yet supported by the Flutter pipeline emitter"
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
// UI32-K-flutter — `--emit-project` Flutter app shell
//
// Mirrors L2 (React, PR #4297), L3 (HTML, PR #4309), L4
// (WebComponent, PR #4315): EmitOptions / ProjectFiles /
// from_pipeline_with_options.
//
// When `--emit-project` is on, emits a flutter-create-shaped
// scaffold alongside the component .dart. Author runs
// `flutter pub get && flutter run -d <device>` to see the
// component on a connected simulator/emulator/desktop window.
// =====================================================================

/// Options controlling the Flutter emitter's behaviour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmitOptions {
    /// Also emit `pubspec.yaml`, `analysis_options.yaml`, `lib/main.dart`,
    /// `test/widget_test.dart`, and `README.md`
    /// alongside the component `.dart` file. Default `false`.
    pub emit_project: bool,

    /// Make the generated application shell require Mosaic's standard Rust
    /// runtime and runtime-provided props. This removes the preview/sample
    /// paths but does not change the reusable component artifact. Default
    /// `false` preserves permissive standalone emission.
    pub require_runtime: bool,

    /// Pinned Flutter SDK constraint to write into
    /// `pubspec.yaml`'s `environment.flutter`. UI32 spec §3.6.3
    /// requires exact pinning. Default `">=3.32.0 <4.0.0"` — the first
    /// stable Flutter release whose native Table exposes explicit
    /// table/row/cell semantics roles.
    /// Caret-pinning is not idiomatic for Flutter SDK constraints
    /// (which use range syntax), so this is the closest exact
    /// equivalent.
    pub pinned_flutter_sdk: String,

    /// Pinned Dart SDK constraint to write into
    /// `pubspec.yaml`'s `environment.sdk`. Default
    /// `">=3.5.0 <4.0.0"` — compatible with the Flutter 3.32 floor.
    pub pinned_dart_sdk: String,

    /// Pubspec package name to write into `pubspec.yaml` `name:`.
    /// If `None`, derived from the component name by kebab→snake
    /// casing and prefixing `mosaic_` (Dart pub requires snake_case
    /// per §3.6.2 Flutter row; the prefix avoids collisions with
    /// Dart's own packages).
    pub package_name: Option<String>,

    /// Story fixture values keyed by slot name. The generated preview shell
    /// reads props from the host at runtime and falls back to a generated
    /// sample when none arrive; a fixture replaces that fallback, so a demo
    /// app or component page shows the story's own values before any host
    /// attaches. Only the permissive shell has a fallback to replace --
    /// `require_runtime` emits `mosaicRequiredValue`, which by design has no
    /// preview value at all. Default empty keeps the generated sample.
    pub slot_values: HashMap<String, String>,

    /// The root component's layout variants the app switches between at run
    /// time, in rule order (UI48 §7.9, ENV3). Empty -- the default -- mounts
    /// the default layout only and leaves every project file byte-for-byte
    /// as before. Each variant's widget must be in the app's `lib/` as
    /// `<Component>.<variant>.dart` (see [`from_pipeline_variant`]).
    pub layout_variants: Vec<LayoutChoice>,
}

/// One run-time layout choice (UI48 §7.9): show `variant` when every
/// condition holds.
///
/// Conditions are keyed by `mosaic-app-runtime`'s **wire names** -- the keys
/// of the report `MosaicHost.environmentReport` builds (`sizeClass`,
/// `pointer`, ...) -- not the manifest's kebab-case axis keys, because the
/// generated selector tests them against that report. The package builder
/// translates them (`EnvironmentAxis::wire_name`); both halves are checked
/// again here before they are written into Dart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutChoice {
    pub variant: String,
    pub conditions: Vec<(String, String)>,
}

impl Default for EmitOptions {
    fn default() -> Self {
        Self {
            emit_project: false,
            require_runtime: false,
            pinned_flutter_sdk: ">=3.32.0 <4.0.0".to_string(),
            pinned_dart_sdk: ">=3.5.0 <4.0.0".to_string(),
            package_name: None,
            slot_values: HashMap::new(),
            layout_variants: Vec::new(),
        }
    }
}

/// Project-shaped artifacts emitted when `EmitOptions::emit_project`
/// is on. These files are enough for `flutter create`, `flutter analyze`,
/// `flutter test`, and `flutter run` to operate without retaining the stock
/// counter-app test or a lint include that is absent from the pubspec.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectFiles {
    /// `pubspec.yaml` — pinned Flutter + Dart SDK constraints,
    /// `flutter:` block with the SDK dep. Package name follows
    /// Dart pub rules (snake_case).
    pub pubspec_yaml: String,
    /// `analysis_options.yaml` — the standard Flutter lint baseline with
    /// generated-code warnings kept visible to `flutter analyze`.
    pub analysis_options_yaml: String,
    /// `lib/main.dart` — `MaterialApp` shell that mounts the
    /// component as the `home:` widget. Imports the component
    /// sibling-relative from the project root.
    pub main_dart: String,
    /// `lib/mosaic_host.dart` — default no-op host hook. App packages
    /// can overwrite this file with a backend-specific bridge via
    /// manifest host assets while the generated shell remains runnable
    /// without a host installed.
    pub mosaic_host_dart: String,
    /// `test/widget_test.dart` — package-name-correct smoke coverage for the
    /// generated Mosaic application shell. Permissive shells mount the app;
    /// runtime-required shells verify the exported widget type without trying
    /// to load a target native library in the test process.
    pub widget_test_dart: String,
    /// `README.md` — prereqs (Flutter SDK), `flutter pub get` +
    /// `flutter run` commands, file map.
    pub readme: String,
}

/// Error shapes specific to the project-shell emission path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectShellError {
    /// The derived Dart-pub name fails the Dart pub naming
    /// convention: lowercase letters/digits/underscores,
    /// MUST start with a letter, no leading underscore.
    /// Per UI32 spec §3.6.2 Flutter row.
    InvalidDartPubName(String),
    /// A layout choice (UI48 §7.9) that cannot be written into the shell:
    /// a variant that cannot name a Dart widget, one chosen twice, or a
    /// condition that is not a wire-name key and a lowercase value.
    InvalidLayoutChoice(String),
}

impl std::fmt::Display for ProjectShellError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProjectShellError::InvalidDartPubName(n) => write!(
                f,
                "derived Dart pub name '{n}' violates the pub naming convention (snake_case: lowercase + digits + underscores, must start with letter)"
            ),
            ProjectShellError::InvalidLayoutChoice(detail) => {
                write!(f, "invalid layout choice: {detail}")
            }
        }
    }
}

impl std::error::Error for ProjectShellError {}

impl From<ProjectShellError> for PipelineEmitError {
    fn from(e: ProjectShellError) -> Self {
        PipelineEmitError::UnsafeSlotName(e.to_string())
    }
}

/// Extended pipeline result — same as `PipelineEmitResult` but
/// carries the optional `ProjectFiles` when `emit_project` is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineEmitResultWithProject {
    pub output: String,
    pub component_name: String,
    pub project: Option<ProjectFiles>,
}

/// Compile a three-file Mosaic pipeline triple to Dart with
/// explicit emit options.
pub fn from_pipeline_with_options(
    interface: &MosmodelComponent,
    layout: &LayoutDef,
    style: &StyleDef,
    options: &EmitOptions,
) -> Result<PipelineEmitResultWithProject, PipelineEmitError> {
    let component = from_pipeline(interface, layout, style)?;

    let project = if options.emit_project {
        Some(build_flutter_project_files(interface, options)?)
    } else {
        None
    };

    Ok(PipelineEmitResultWithProject {
        output: component.output,
        component_name: component.component_name,
        project,
    })
}

/// Build the three Flutter app-shell side files for a single
/// component.
fn build_flutter_project_files(
    interface: &MosmodelComponent,
    options: &EmitOptions,
) -> Result<ProjectFiles, ProjectShellError> {
    let name = &interface.component;
    let pub_name = match &options.package_name {
        Some(p) => p.clone(),
        None => format!("mosaic_{}", pascal_to_snake_for_pub(name)),
    };
    if !is_valid_dart_pub_name(&pub_name) {
        return Err(ProjectShellError::InvalidDartPubName(pub_name));
    }
    validate_layout_choices(name, &options.layout_variants)?;

    Ok(ProjectFiles {
        pubspec_yaml: build_pubspec_yaml(&pub_name, options),
        analysis_options_yaml: build_analysis_options_yaml(),
        main_dart: build_main_dart(
            name,
            &interface.slots,
            options.require_runtime,
            &options.slot_values,
            &options.layout_variants,
        ),
        mosaic_host_dart: build_mosaic_host_dart(
            options.require_runtime,
            !options.layout_variants.is_empty(),
        ),
        widget_test_dart: build_widget_test_dart(&pub_name, options.require_runtime),
        readme: format!(
            "{}\n## Analyze and test\n\nMosaic supplies `analysis_options.yaml`, the matching `flutter_lints` dependency, and `test/widget_test.dart` before Flutter creates platform runners. The bootstrap therefore preserves a package-name-correct smoke test instead of installing the stock counter-app test.\n\n```sh\nflutter analyze\nflutter test\n```\n",
            build_flutter_readme(&pub_name, name, options.require_runtime)
        ),
    })
}

/// Check every layout choice before any of it is spliced into Dart
/// (UI48 §7.9). The variant becomes a widget class name and a string
/// literal, each condition a map entry `'<axis>': '<value>'`, so each must
/// be exactly the shape the manifest produces: a variant
/// [`variant_widget_name`] accepts, whose widget is chosen once and is not
/// a shell name, an axis that is a camelCase wire name (ASCII letters only)
/// and a value of lowercase letters and `-`. Nothing here can carry a
/// quote, a backslash or a `$`.
///
/// "Chosen once" is keyed on the WIDGET, not the variant string: `touch`
/// and `Touch`, or `task-list` and `task_list`, are two strings but one
/// class (`CardTouch`, `CardTaskList`), which two imports would make
/// ambiguous. (`discover_variants` refuses such pairs of files; this is the
/// same guard for a caller that builds the options itself.)
fn validate_layout_choices(
    component: &str,
    choices: &[LayoutChoice],
) -> Result<(), ProjectShellError> {
    let mut seen = HashSet::new();
    for choice in choices {
        let axis_ok =
            |axis: &str| !axis.is_empty() && axis.chars().all(|c| c.is_ascii_alphabetic());
        let value_ok = |value: &str| {
            !value.is_empty() && value.chars().all(|c| c.is_ascii_lowercase() || c == '-')
        };
        let widget_ok = match variant_widget_name(component, &choice.variant) {
            Some(widget) => !SHELL_RESERVED_NAMES.contains(&widget.as_str()) && seen.insert(widget),
            None => false,
        };
        if !widget_ok
            || !choice
                .conditions
                .iter()
                .all(|(axis, value)| axis_ok(axis) && value_ok(value))
        {
            return Err(ProjectShellError::InvalidLayoutChoice(format!(
                "layout variant `{}` of {component}",
                choice.variant
            )));
        }
    }
    Ok(())
}

/// PascalCase → snake_case for Dart pub naming. `Hello` → `hello`;
/// `ProfileCard` → `profile_card`.
fn pascal_to_snake_for_pub(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            out.push('_');
        }
        for d in c.to_lowercase() {
            out.push(d);
        }
    }
    out
}

/// Validate Dart pub name per §3.6.2 Flutter row:
/// `[a-z][a-z0-9_]*` (lowercase, digits, underscores; must start
/// with letter; no leading underscore). Dart pub rejects names
/// with hyphens, uppercase, or leading digit/underscore.
fn is_valid_dart_pub_name(s: &str) -> bool {
    if s.is_empty() || s.len() > 64 {
        return false;
    }
    let first = s.chars().next().unwrap();
    if !first.is_ascii_lowercase() {
        return false;
    }
    s.chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

const BANNER_DART: &str = "// AUTO-GENERATED by mosaic-compile --emit-project. Edits will be overwritten on next emit.\n// Fork the file (remove this banner) to customise.\n";
const BANNER_YAML: &str = "# AUTO-GENERATED by mosaic-compile --emit-project. Edits will be overwritten on next emit.\n# Fork the file (remove this banner) to customise.\n";
const BANNER_MD: &str = "<!-- AUTO-GENERATED by mosaic-compile in emit-project mode. Edits will be overwritten on next emit. -->\n<!-- Fork the file (remove this banner) to customise. -->\n";

fn build_pubspec_yaml(pub_name: &str, options: &EmitOptions) -> String {
    format!(
        "{BANNER_YAML}name: {pub_name}\ndescription: Auto-generated Flutter shell for a Mosaic component.\npublish_to: 'none'\nversion: 0.0.0\n\nenvironment:\n  sdk: '{}'\n  flutter: '{}'\n\ndependencies:\n  flutter:\n    sdk: flutter\n\ndev_dependencies:\n  flutter_lints: '>=6.0.0 <7.0.0'\n  flutter_test:\n    sdk: flutter\n\nflutter:\n  uses-material-design: true\n",
        options.pinned_dart_sdk, options.pinned_flutter_sdk,
    )
}

fn build_analysis_options_yaml() -> String {
    format!(
        "{BANNER_YAML}include: package:flutter_lints/flutter.yaml\n\nanalyzer:\n  errors:\n    unused_import: error\n    unused_local_variable: error\n\nlinter:\n  rules:\n    # Mosaic component artifacts retain their PascalCase component identity.\n    file_names: false\n\n"
    )
}

fn build_widget_test_dart(pub_name: &str, require_runtime: bool) -> String {
    if require_runtime {
        return format!(
            "{BANNER_DART}import 'package:flutter_test/flutter_test.dart';\nimport 'package:{pub_name}/main.dart';\n\nvoid main() {{\n  test('exports the generated Mosaic app widget', () {{\n    expect(MosaicApp, isNotNull);\n  }});\n}}\n"
        );
    }

    format!(
        "{BANNER_DART}import 'package:flutter/material.dart';\nimport 'package:flutter_test/flutter_test.dart';\nimport 'package:{pub_name}/main.dart';\n\nvoid main() {{\n  testWidgets('mounts the generated Mosaic app shell', (tester) async {{\n    await tester.pumpWidget(const MosaicApp());\n    await tester.pump();\n\n    expect(find.byType(MaterialApp), findsOneWidget);\n  }});\n}}\n"
    )
}

fn build_main_dart(
    component_name: &str,
    slots: &[SlotDecl],
    require_runtime: bool,
    slot_values: &HashMap<String, String>,
    layout_variants: &[LayoutChoice],
) -> String {
    if require_runtime {
        return build_runtime_required_main_dart(component_name, slots, layout_variants);
    }
    build_permissive_main_dart(component_name, slots, slot_values, layout_variants)
}

// =====================================================================
// UI48 ENV3 (§7.9) — the layout selector a shell with variants carries
//
// Without variants every piece below is the empty string, so a package
// with one layout gets exactly the shell it always had. With them:
//
//   import 'EngramApp.touch.dart';            <- every selectable variant
//
//   class _MosaicAppState ... {
//     Widget _mosaicLayoutRoot(BuildContext context) {
//       ...environment from MediaQuery, reduced by MosaicHost...
//       switch (mosaicLayoutVariant(environment)) {
//         case 'touch':
//           return EngramAppTouch(...same arguments...);
//         default:
//           return EngramApp(...);
//       }
//     }
//     ... home: ... Builder(builder: _mosaicLayoutRoot) ...
//   }
//
//   const mosaicLayoutRules = [('touch', {'pointer': 'coarse'})];
//   String? mosaicLayoutVariant(Map<String, String> environment) { ... }
//
// The `Builder` is what makes the swap happen on the frame the window
// changes. The shell's own `build` only runs on setState; the Builder's
// context sits below MaterialApp's MediaQuery, so reading the size there
// registers it for exactly the aspects it read, and a resize across a
// threshold rebuilds it -- and only it -- with the other root.
// =====================================================================

/// `import '<Component>.<variant>.dart';` for each selectable variant.
/// Only those: an import of a variant nothing switches to would be unused,
/// which the generated `analysis_options.yaml` makes an error.
fn layout_variant_imports(component_name: &str, layout_variants: &[LayoutChoice]) -> String {
    layout_variants
        .iter()
        .map(|choice| format!("import '{component_name}.{}.dart';\n", choice.variant))
        .collect()
}

/// The `_mosaicLayoutRoot` method of the shell's state: the environment the
/// window shows, the variant it selects, and that variant's widget built
/// with the same arguments as the default's. `root_for(widget)` writes one
/// constructor call; the shells differ only in how they read props.
fn layout_root_method(
    component_name: &str,
    layout_variants: &[LayoutChoice],
    root_for: impl Fn(&str) -> String,
) -> String {
    if layout_variants.is_empty() {
        return String::new();
    }
    let mut cases = String::new();
    for choice in layout_variants {
        let widget = variant_widget_name(component_name, &choice.variant)
            .expect("layout choices are validated before the shell is built");
        write!(
            cases,
            "      case '{}':\n        return {};\n",
            choice.variant,
            root_for(&widget)
        )
        .unwrap();
    }
    format!(
        concat!(
            "  // UI48 ENV3 (§7.9): the layout the window's environment selects.\n",
            "  //\n",
            "  // Built by a Builder below MaterialApp's MediaQuery, reading the same\n",
            "  // aspects the environment report does, so a change to exactly those\n",
            "  // rebuilds just this and mounts the other root with the same props.\n",
            "  // The app's state lives in the runtime (or, with no runtime, in this\n",
            "  // State), so swapping roots loses nothing but the old root's own\n",
            "  // widget-local state. The keys are mosaic-app-runtime's wire names --\n",
            "  // what MosaicHost.environmentReport answers and the rules test.\n",
            "  Widget _mosaicLayoutRoot(BuildContext context) {{\n",
            "    final size = MediaQuery.sizeOf(context);\n",
            "    final environment = MosaicHost.environmentReport(\n",
            "      size.width,\n",
            "      size.height,\n",
            "      MediaQuery.platformBrightnessOf(context) == Brightness.dark,\n",
            "      reduceMotion: MediaQuery.disableAnimationsOf(context),\n",
            "    );\n",
            "    switch (mosaicLayoutVariant(environment)) {{\n",
            "{cases}",
            "      default:\n",
            "        return {default_root};\n",
            "    }}\n",
            "  }}\n\n",
        ),
        cases = cases,
        default_root = root_for(component_name),
    )
}

/// The rules as data, in rule order, and the pure function that applies
/// them: `select_variant`'s semantics (`mosaic-package-manifest`) -- the
/// first rule whose conditions all hold, else `null` for the default
/// layout. A rule with no conditions always holds. Public, so a widget test
/// can ask the selector directly.
fn layout_selector_dart(layout_variants: &[LayoutChoice]) -> String {
    if layout_variants.is_empty() {
        return String::new();
    }
    let mut rules = String::new();
    for choice in layout_variants {
        let conditions = choice
            .conditions
            .iter()
            .map(|(axis, value)| format!("'{axis}': '{value}'"))
            .collect::<Vec<_>>()
            .join(", ");
        writeln!(
            rules,
            "  ('{}', <String, String>{{{conditions}}}),",
            choice.variant
        )
        .unwrap();
    }
    format!(
        concat!(
            "/// Which layout variant the window's environment selects (UI48 §7.9):\n",
            "/// the package's `[[app.layouts]]` rules, or the conventional ones, in\n",
            "/// rule order, keyed by mosaic-app-runtime's wire names.\n",
            "const List<(String, Map<String, String>)> mosaicLayoutRules =\n",
            "    <(String, Map<String, String>)>[\n",
            "{rules}",
            "];\n\n",
            "/// The first variant whose conditions all hold, or null for the default\n",
            "/// layout.\n",
            "String? mosaicLayoutVariant(Map<String, String> environment) {{\n",
            "  for (final (variant, conditions) in mosaicLayoutRules) {{\n",
            "    if (conditions.entries.every(\n",
            "      (condition) => environment[condition.key] == condition.value,\n",
            "    )) {{\n",
            "      return variant;\n",
            "    }}\n",
            "  }}\n",
            "  return null;\n",
            "}}\n\n",
        ),
        rules = rules,
    )
}

fn build_permissive_main_dart(
    component_name: &str,
    slots: &[SlotDecl],
    slot_values: &HashMap<String, String>,
    layout_variants: &[LayoutChoice],
) -> String {
    // With layout variants the root is chosen at run time (UI48 §7.9); a
    // sample shell has no runtime to report to, but it still reads the
    // window to choose.
    let root_widget = if layout_variants.is_empty() {
        build_root_widget_constructor(component_name, slots, slot_values)
    } else {
        "Builder(builder: _mosaicLayoutRoot)".to_string()
    };
    let layout_root = layout_root_method(component_name, layout_variants, |widget| {
        build_root_widget_constructor(widget, slots, slot_values)
    });
    let variant_imports = layout_variant_imports(component_name, layout_variants);
    let layout_selector = layout_selector_dart(layout_variants);
    let host_props_field = if slots.is_empty() {
        String::new()
    } else {
        "  Map<String, Object?> _hostProps = const <String, Object?>{};\n".to_string()
    };
    let apply_host_props = if slots.is_empty() {
        String::new()
    } else {
        concat!(
            "    final nextProps = mosaicMap(response['props']);\n",
            "    if (nextProps.isNotEmpty) {\n",
            "      setState(() {\n",
            "        _hostProps = nextProps;\n",
            "      });\n",
            "    }\n"
        )
        .to_string()
    };
    format!(
        concat!(
            "{banner}",
            "import 'dart:async';\n",
            "import 'package:flutter/material.dart';\n",
            "import '{component_name}.dart';\n",
            "{variant_imports}",
            "import 'mosaic_host.dart';\n\n",
            "void main() {{\n",
            "  runApp(const MosaicApp());\n",
            "}}\n\n",
            "class MosaicApp extends StatefulWidget {{\n",
            "  const MosaicApp({{super.key, this.mosaicHost}});\n\n",
            "  final MosaicHost? mosaicHost;\n\n",
            "  @override\n",
            "  State<MosaicApp> createState() => _MosaicAppState();\n",
            "}}\n\n",
            "class _MosaicAppState extends State<MosaicApp> {{\n",
            "  late final MosaicHost? _mosaicHost;\n",
            "{host_props_field}\n",
            "  @override\n",
            "  void initState() {{\n",
            "    super.initState();\n",
            "    _mosaicHost = widget.mosaicHost ?? MosaicHost.load();\n",
            "    _mosaicHost?.setPropsChangedHandler(() =>\n",
            "        _queueMosaicResponse(_mosaicHost.props()));\n",
            "    _queueMosaicResponse(_mosaicHost?.props());\n",
            "  }}\n\n",
            "  @override\n",
            "  void dispose() {{\n",
            "    _mosaicHost?.dispose();\n",
            "    super.dispose();\n",
            "  }}\n\n",
            "  void _queueMosaicResponse(\n",
            "    FutureOr<Map<String, Object?>?>? responseOrFuture,\n",
            "  ) {{\n",
            "    if (responseOrFuture == null) return;\n",
            "    Future<Map<String, Object?>?>.value(responseOrFuture)\n",
            "        .then(_applyMosaicResponse)\n",
            "        .catchError((Object error) {{\n",
            "      debugPrint('host error: $error');\n",
            "    }});\n",
            "  }}\n\n",
            "  void _applyMosaicResponse(Map<String, Object?>? response) {{\n",
            "    if (response == null) return;\n",
            "    if (!mounted) return;\n",
            "    final hostIntent = mosaicMap(response['hostIntent']);\n",
            "    final error = response['error'];\n",
            "{apply_host_props}",
            "    if (hostIntent.isNotEmpty) {{\n",
            "      debugPrint('hostIntent: $hostIntent');\n",
            "    }}\n",
            "    if (error != null) {{\n",
            "      debugPrint('host error: $error');\n",
            "    }}\n",
            "  }}\n\n",
            "{layout_root}",
            "  @override\n",
            "  Widget build(BuildContext context) {{\n",
            "    return MaterialApp(\n",
            "      title: '{component_name}',\n",
            "      home: Scaffold(\n",
            "        appBar: AppBar(title: const Text('{component_name}')),\n",
            "        body: Center(\n",
            "          child: {root_widget},\n",
            "        ),\n",
            "      ),\n",
            "    );\n",
            "  }}\n",
            "}}\n\n",
            "{layout_selector}",
            "Map<String, Object?> mosaicMap(Object? value) {{\n",
            "  if (value is Map<String, Object?>) return value;\n",
            "  if (value is Map) {{\n",
            "    return Map<String, Object?>.fromEntries(\n",
            "      value.entries.where((entry) => entry.key is String).map(\n",
            "        (entry) => MapEntry(entry.key as String, entry.value),\n",
            "      ),\n",
            "    );\n",
            "  }}\n",
            "  return const <String, Object?>{{}};\n",
            "}}\n\n",
            "String mosaicString(Map<String, Object?> props, String name, String fallback) =>\n",
            "    props[name]?.toString() ?? fallback;\n\n",
            "double mosaicDouble(Map<String, Object?> props, String name, double fallback) {{\n",
            "  final value = props[name];\n",
            "  if (value is num) return value.toDouble();\n",
            "  if (value is String) return double.tryParse(value) ?? fallback;\n",
            "  return fallback;\n",
            "}}\n\n",
            "bool mosaicBoolean(Map<String, Object?> props, String name, bool fallback) {{\n",
            "  final value = props[name];\n",
            "  if (value is bool) return value;\n",
            "  if (value is String) {{\n",
            "    final lowered = value.toLowerCase();\n",
            "    if (lowered == 'true') return true;\n",
            "    if (lowered == 'false') return false;\n",
            "  }}\n",
            "  return fallback;\n",
            "}}\n\n",
            "List<String> mosaicStringList(\n",
            "  Map<String, Object?> props,\n",
            "  String name, [\n",
            "  List<String> fallback = const <String>[],\n",
            "]) {{\n",
            "  final value = props[name];\n",
            "  if (value is List) {{\n",
            "    return value.map((item) => item.toString()).toList(growable: false);\n",
            "  }}\n",
            "  return fallback;\n",
            "}}\n\n",
            "List<List<String>> mosaicStringListList(\n",
            "  Map<String, Object?> props,\n",
            "  String name, [\n",
            "  List<List<String>> fallback = const <List<String>>[],\n",
            "]) {{\n",
            "  final value = props[name];\n",
            "  if (value is List) {{\n",
            "    return value.map((row) {{\n",
            "      if (row is List) {{\n",
            "        return row.map((item) => item.toString()).toList(growable: false);\n",
            "      }}\n",
            "      return const <String>[];\n",
            "    }}).toList(growable: false);\n",
            "  }}\n",
            "  return fallback;\n",
            "}}\n\n",
            "List<double> mosaicDoubleList(Map<String, Object?> props, String name) {{\n",
            "  final value = props[name];\n",
            "  if (value is List) {{\n",
            "    return value\n",
            "        .map((item) {{\n",
            "          if (item is num) return item.toDouble();\n",
            "          if (item is String) return double.tryParse(item);\n",
            "          return null;\n",
            "        }})\n",
            "        .whereType<double>()\n",
            "        .toList(growable: false);\n",
            "  }}\n",
            "  return const <double>[];\n",
            "}}\n\n",
            "List<bool> mosaicBooleanList(Map<String, Object?> props, String name) {{\n",
            "  final value = props[name];\n",
            "  if (value is List) {{\n",
            "    return value\n",
            "        .map((item) {{\n",
            "          if (item is bool) return item;\n",
            "          if (item is String) {{\n",
            "            final lowered = item.toLowerCase();\n",
            "            if (lowered == 'true') return true;\n",
            "            if (lowered == 'false') return false;\n",
            "          }}\n",
            "          return null;\n",
            "        }})\n",
            "        .whereType<bool>()\n",
            "        .toList(growable: false);\n",
            "  }}\n",
            "  return const <bool>[];\n",
            "}}\n\n",
            "Widget mosaicWidget(\n",
            "  Map<String, Object?> props,\n",
            "  String name,\n",
            "  Widget fallback,\n",
            ") {{\n",
            "  final value = props[name];\n",
            "  return value is Widget ? value : fallback;\n",
            "}}\n"
        ),
        banner = BANNER_DART,
        component_name = component_name,
        root_widget = root_widget,
        host_props_field = host_props_field,
        apply_host_props = apply_host_props,
        variant_imports = variant_imports,
        layout_root = layout_root,
        layout_selector = layout_selector,
    )
}

fn build_runtime_required_main_dart(
    component_name: &str,
    slots: &[SlotDecl],
    layout_variants: &[LayoutChoice],
) -> String {
    // With layout variants the root is chosen at run time (UI48 §7.9), from
    // the same MediaQuery aspects `_observeEnvironment` reports.
    let root_widget = if layout_variants.is_empty() {
        build_runtime_required_root_widget_constructor(component_name, slots)
    } else {
        "Builder(builder: _mosaicLayoutRoot)".to_string()
    };
    let layout_root = layout_root_method(component_name, layout_variants, |widget| {
        build_runtime_required_root_widget_constructor(widget, slots)
    });
    let variant_imports = layout_variant_imports(component_name, layout_variants);
    let layout_selector = layout_selector_dart(layout_variants);
    let host_props_field = if slots.is_empty() {
        String::new()
    } else {
        "  Map<String, Object?> _hostProps = const <String, Object?>{};\n".to_string()
    };
    let next_props = if slots.is_empty() {
        String::new()
    } else {
        "    final nextProps = mosaicMap(response['props']);\n".to_string()
    };
    let assign_host_props = if slots.is_empty() {
        String::new()
    } else {
        "      _hostProps = nextProps;\n".to_string()
    };
    format!(
        concat!(
            "{banner}",
            "import 'dart:async';\n",
            "import 'package:flutter/material.dart';\n",
            "import '{component_name}.dart';\n",
            "{variant_imports}",
            "import 'mosaic_host.dart';\n\n",
            "void main() {{\n",
            "  runApp(MosaicApp());\n",
            "}}\n\n",
            "typedef MosaicHostLoader = MosaicHost Function();\n\n",
            "class MosaicApp extends StatefulWidget {{\n",
            "  const MosaicApp({{\n",
            "    super.key,\n",
            "    this.mosaicHost,\n",
            "    this.mosaicHostLoader = MosaicHost.loadRequired,\n",
            "  }});\n\n",
            "  final MosaicHost? mosaicHost;\n",
            "  final MosaicHostLoader mosaicHostLoader;\n\n",
            "  @override\n",
            "  State<MosaicApp> createState() => _MosaicAppState();\n",
            "}}\n\n",
            "class _MosaicAppState extends State<MosaicApp> {{\n",
            "  MosaicHost? _mosaicHost;\n",
            "  bool _usedProvidedHost = false;\n",
            "{host_props_field}",
            "  bool _hostReady = false;\n",
            "  String? _startupFailure;\n",
            "  // UI48 ENV4 (§7.8): the window's environment as the last build saw it,\n",
            "  // and whether a report of it is already waiting for the end of a frame.\n",
            "  Map<String, String>? _environment;\n",
            "  bool _environmentReportQueued = false;\n\n",
            "  @override\n",
            "  void initState() {{\n",
            "    super.initState();\n",
            "    WidgetsBinding.instance.addPostFrameCallback((_) => _beginStartup());\n",
            "  }}\n\n",
            "  void _beginStartup() {{\n",
            "    if (!mounted) return;\n",
            "    final previousHost = _mosaicHost;\n",
            "    _mosaicHost = null;\n",
            "    previousHost?.dispose();\n",
            "    try {{\n",
            "      final providedHost = _usedProvidedHost ? null : widget.mosaicHost;\n",
            "      _usedProvidedHost = true;\n",
            "      final host = providedHost ?? widget.mosaicHostLoader();\n",
            "      _mosaicHost = host;\n",
            "      host.setPropsChangedHandler(() => _queueMosaicResponse(host.props()));\n",
            "      _queueMosaicResponse(host.props());\n",
            "    }} on Object catch (error) {{\n",
            "      _showStartupFailure(error);\n",
            "    }}\n",
            "  }}\n\n",
            "  void _showStartupFailure(Object error) {{\n",
            "    final failedHost = _mosaicHost;\n",
            "    _mosaicHost = null;\n",
            "    failedHost?.dispose();\n",
            "    if (!mounted) return;\n",
            "    setState(() {{\n",
            "      _hostReady = false;\n",
            "      _startupFailure = error.toString();\n",
            "    }});\n",
            "  }}\n\n",
            "  void _retryStartup() {{\n",
            "    setState(() {{\n",
            "      _hostReady = false;\n",
            "      _startupFailure = null;\n",
            "    }});\n",
            "    WidgetsBinding.instance.addPostFrameCallback((_) => _beginStartup());\n",
            "  }}\n\n",
            "  @override\n",
            "  void dispose() {{\n",
            "    _mosaicHost?.dispose();\n",
            "    super.dispose();\n",
            "  }}\n\n",
            "  void _queueMosaicResponse(\n",
            "    FutureOr<Map<String, Object?>?>? responseOrFuture,\n",
            "  ) {{\n",
            "    if (responseOrFuture == null) {{\n",
            "      _showStartupFailure(StateError('Mosaic runtime returned no response'));\n",
            "      return;\n",
            "    }}\n",
            "    Future<Map<String, Object?>?>.value(responseOrFuture).then((response) {{\n",
            "      if (response == null) {{\n",
            "        throw StateError('Mosaic runtime returned no response');\n",
            "      }}\n",
            "      _applyMosaicResponse(response);\n",
            "    }}).catchError((Object error, StackTrace stackTrace) {{\n",
            "      _showStartupFailure(error);\n",
            "    }});\n",
            "  }}\n\n",
            "  void _applyMosaicResponse(Map<String, Object?> response) {{\n",
            "    if (!response.containsKey('props')) {{\n",
            "      throw StateError('Mosaic runtime response did not include props');\n",
            "    }}\n",
            "{next_props}",
            "    final hostIntent = mosaicMap(response['hostIntent']);\n",
            "    final error = response['error'];\n",
            "    if (!mounted) return;\n",
            "    setState(() {{\n",
            "{assign_host_props}",
            "      _hostReady = true;\n",
            "      _startupFailure = null;\n",
            "    }});\n",
            "    if (hostIntent.isNotEmpty) {{\n",
            "      debugPrint('hostIntent: $hostIntent');\n",
            "    }}\n",
            "    if (error != null) {{\n",
            "      debugPrint('host error: $error');\n",
            "    }}\n",
            "  }}\n\n",
            "  // UI48 ENV4 (§7.8): tell the runtime the window's size class,\n",
            "  // orientation, colour scheme and reduce-motion setting once it has\n",
            "  // started, then whenever one of them changes.\n",
            "  //\n",
            "  // MaterialApp's builder runs below the MediaQuery the app provides and\n",
            "  // above every route, so it sees the whole window. Reading only the\n",
            "  // aspects the report needs (size, platform brightness -- the rendered\n",
            "  // theme, since themeMode is system -- and disableAnimations) makes a\n",
            "  // change to exactly those rebuild it, and nothing else. It only records\n",
            "  // and queues: dispatching here would call into the runtime, and\n",
            "  // setState, in the middle of a build.\n",
            "  Widget _observeEnvironment(BuildContext context, Widget? child) {{\n",
            "    final size = MediaQuery.sizeOf(context);\n",
            "    _environment = MosaicHost.environmentReport(\n",
            "      size.width,\n",
            "      size.height,\n",
            "      MediaQuery.platformBrightnessOf(context) == Brightness.dark,\n",
            "      reduceMotion: MediaQuery.disableAnimationsOf(context),\n",
            "    );\n",
            "    _queueEnvironmentReport();\n",
            "    return child ?? const SizedBox.shrink();\n",
            "  }}\n\n",
            "  // Reports once the frame being built is done, never during it. One report\n",
            "  // is queued at a time and it sends whatever the LAST build saw, so a burst\n",
            "  // of resize frames costs one.\n",
            "  void _queueEnvironmentReport() {{\n",
            "    if (_environmentReportQueued) return;\n",
            "    _environmentReportQueued = true;\n",
            "    WidgetsBinding.instance.addPostFrameCallback((_) {{\n",
            "      _environmentReportQueued = false;\n",
            "      _reportEnvironment();\n",
            "    }});\n",
            "  }}\n\n",
            "  // The host sends only a report that differs from the last one the runtime\n",
            "  // took (or refused), so dragging an edge sends nothing until a threshold\n",
            "  // is crossed, and a retried start reports afresh to its new host. Nothing\n",
            "  // is reported before the runtime is up and showing.\n",
            "  void _reportEnvironment() {{\n",
            "    final host = _mosaicHost;\n",
            "    final environment = _environment;\n",
            "    if (!mounted) {{\n",
            "      mosaicNativeDiagnostic('environment_report', 'unmounted');\n",
            "      return;\n",
            "    }}\n",
            "    if (!_hostReady) {{\n",
            "      mosaicNativeDiagnostic('environment_report', 'host_not_ready');\n",
            "      return;\n",
            "    }}\n",
            "    if (host == null) {{\n",
            "      mosaicNativeDiagnostic('environment_report', 'host_absent');\n",
            "      return;\n",
            "    }}\n",
            "    if (environment == null) {{\n",
            "      mosaicNativeDiagnostic('environment_report', 'environment_absent');\n",
            "      return;\n",
            "    }}\n",
            "    try {{\n",
            "      // Null: nothing new to show -- the app did not react, or nothing\n",
            "      // was sent. An answer with props is shown like an event's; a\n",
            "      // failure is only logged. A resize is not something the user did,\n",
            "      // so it never replaces the screen with a startup failure.\n",
            "      mosaicNativeDiagnostic('environment_report', 'dart_attempted');\n",
            "      final answer = host.reportEnvironment(environment);\n",
            "      if (answer == null) {{\n",
            "        mosaicNativeDiagnostic('environment_report', 'returned_no_visible_change');\n",
            "        return;\n",
            "      }}\n",
            "      mosaicNativeDiagnostic('environment_report', 'returned_visible_answer');\n",
            "      if (answer['props'] is Map) {{\n",
            "        _applyMosaicResponse(answer);\n",
            "        return;\n",
            "      }}\n",
            "      final error = answer['error'];\n",
            "      if (error != null) {{\n",
            "        debugPrint('host error: $error');\n",
            "      }}\n",
            "    }} on Object catch (error) {{\n",
            "      mosaicNativeDiagnostic('environment_report', 'threw');\n",
            "      debugPrint('host error: Mosaic environment report failed: $error');\n",
            "    }}\n",
            "  }}\n\n",
            "{layout_root}",
            "  @override\n",
            "  Widget build(BuildContext context) {{\n",
            "    return MaterialApp(\n",
            "      title: '{component_name}',\n",
            "      theme: ThemeData.light(),\n",
            "      darkTheme: ThemeData.dark(),\n",
            "      themeMode: ThemeMode.system,\n",
            "      builder: _observeEnvironment,\n",
            "      home: Scaffold(\n",
            "        appBar: AppBar(title: const Text('{component_name}')),\n",
            "        body: Center(\n",
            "          child: _startupFailure != null\n",
            "              ? Semantics(\n",
            "                  key: const Key('mosaic-startup-failure'),\n",
            "                  container: true,\n",
            "                  liveRegion: true,\n",
            "                  child: Padding(\n",
            "                    padding: const EdgeInsets.all(32),\n",
            "                    child: Column(\n",
            "                      mainAxisSize: MainAxisSize.min,\n",
            "                      crossAxisAlignment: CrossAxisAlignment.start,\n",
            "                      children: [\n",
            "                        Text(\n",
            "                          '{component_name} could not start',\n",
            "                          style: Theme.of(context).textTheme.headlineSmall,\n",
            "                        ),\n",
            "                        const SizedBox(height: 12),\n",
            "                        SelectableText(_startupFailure!),\n",
            "                        const SizedBox(height: 12),\n",
            "                        const Text(\n",
            "                          'Your saved tasks have not been changed. Retrying is safe.',\n",
            "                        ),\n",
            "                        const SizedBox(height: 20),\n",
            "                        ElevatedButton(\n",
            "                          key: const Key('mosaic-startup-retry'),\n",
            "                          onPressed: _retryStartup,\n",
            "                          child: const Text('Try again'),\n",
            "                        ),\n",
            "                      ],\n",
            "                    ),\n",
            "                  ),\n",
            "                )\n",
            "              : _hostReady\n",
            "                  ? {root_widget}\n",
            "                  : Semantics(\n",
            "                      key: const Key('mosaic-startup-loading'),\n",
            "                      label: 'Starting {component_name}',\n",
            "                      liveRegion: true,\n",
            "                      child: const CircularProgressIndicator(),\n",
            "                    ),\n",
            "        ),\n",
            "      ),\n",
            "    );\n",
            "  }}\n",
            "}}\n\n",
            "{layout_selector}",
            "Map<String, Object?> mosaicMap(Object? value) {{\n",
            "  if (value is Map<String, Object?>) return value;\n",
            "  if (value is Map) {{\n",
            "    return Map<String, Object?>.fromEntries(\n",
            "      value.entries.where((entry) => entry.key is String).map(\n",
            "        (entry) => MapEntry(entry.key as String, entry.value),\n",
            "      ),\n",
            "    );\n",
            "  }}\n",
            "  return const <String, Object?>{{}};\n",
            "}}\n\n",
            "String? mosaicOptionalString(Map<String, Object?> props, String name) {{\n",
            "  final value = props[name];\n",
            "  return value?.toString();\n",
            "}}\n\n",
            "double? mosaicOptionalDouble(Map<String, Object?> props, String name) {{\n",
            "  final value = props[name];\n",
            "  if (value == null) return null;\n",
            "  if (value is num) return value.toDouble();\n",
            "  if (value is String) {{\n",
            "    final parsed = double.tryParse(value);\n",
            "    if (parsed != null) return parsed;\n",
            "  }}\n",
            "  throw StateError(\"Mosaic runtime prop '$name' is not a number\");\n",
            "}}\n\n",
            "bool? mosaicOptionalBoolean(Map<String, Object?> props, String name) {{\n",
            "  final value = props[name];\n",
            "  if (value == null) return null;\n",
            "  if (value is bool) return value;\n",
            "  if (value is String) {{\n",
            "    final lowered = value.toLowerCase();\n",
            "    if (lowered == 'true') return true;\n",
            "    if (lowered == 'false') return false;\n",
            "  }}\n",
            "  throw StateError(\"Mosaic runtime prop '$name' is not a boolean\");\n",
            "}}\n\n",
            "List<String>? mosaicOptionalStringList(\n",
            "  Map<String, Object?> props,\n",
            "  String name,\n",
            ") {{\n",
            "  final value = props[name];\n",
            "  if (value == null) return null;\n",
            "  if (value is! List) {{\n",
            "    throw StateError(\"Mosaic runtime prop '$name' is not a list\");\n",
            "  }}\n",
            "  return value.map((item) {{\n",
            "    if (item == null) {{\n",
            "      throw StateError(\"Mosaic runtime prop '$name' contains null\");\n",
            "    }}\n",
            "    return item.toString();\n",
            "  }}).toList(growable: false);\n",
            "}}\n\n",
            "List<double>? mosaicOptionalDoubleList(\n",
            "  Map<String, Object?> props,\n",
            "  String name,\n",
            ") {{\n",
            "  final value = props[name];\n",
            "  if (value == null) return null;\n",
            "  if (value is! List) {{\n",
            "    throw StateError(\"Mosaic runtime prop '$name' is not a list\");\n",
            "  }}\n",
            "  return value.map((item) {{\n",
            "    if (item is num) return item.toDouble();\n",
            "    if (item is String) {{\n",
            "      final parsed = double.tryParse(item);\n",
            "      if (parsed != null) return parsed;\n",
            "    }}\n",
            "    throw StateError(\"Mosaic runtime prop '$name' contains a non-number\");\n",
            "  }}).toList(growable: false);\n",
            "}}\n\n",
            "List<bool>? mosaicOptionalBooleanList(\n",
            "  Map<String, Object?> props,\n",
            "  String name,\n",
            ") {{\n",
            "  final value = props[name];\n",
            "  if (value == null) return null;\n",
            "  if (value is! List) {{\n",
            "    throw StateError(\"Mosaic runtime prop '$name' is not a list\");\n",
            "  }}\n",
            "  return value.map((item) {{\n",
            "    if (item is bool) return item;\n",
            "    if (item is String) {{\n",
            "      final lowered = item.toLowerCase();\n",
            "      if (lowered == 'true') return true;\n",
            "      if (lowered == 'false') return false;\n",
            "    }}\n",
            "    throw StateError(\"Mosaic runtime prop '$name' contains a non-boolean\");\n",
            "  }}).toList(growable: false);\n",
            "}}\n\n",
            "typedef MosaicValueDecoder<T> = T Function(Object? value, String path);\n\n",
            "// ignore: unused_element\n",
            "List<T> _mosaicDecodeList<T>(\n",
            "  Object? value,\n",
            "  String path,\n",
            "  MosaicValueDecoder<T> decodeItem,\n",
            ") {{\n",
            "  if (value is! List) {{\n",
            "    throw StateError(\"Mosaic runtime prop '$path' is not a list\");\n",
            "  }}\n",
            "  return List<T>.generate(\n",
            "    value.length,\n",
            "    (index) => decodeItem(value[index], '$path[$index]'),\n",
            "    growable: false,\n",
            "  );\n",
            "}}\n\n",
            "// ignore: unused_element\n",
            "String _mosaicDecodeString(Object? value, String path) {{\n",
            "  if (value == null) {{\n",
            "    throw StateError(\"Mosaic runtime prop '$path' is null\");\n",
            "  }}\n",
            "  return value.toString();\n",
            "}}\n\n",
            "// ignore: unused_element\n",
            "double _mosaicDecodeDouble(Object? value, String path) {{\n",
            "  if (value is num) return value.toDouble();\n",
            "  if (value is String) {{\n",
            "    final parsed = double.tryParse(value);\n",
            "    if (parsed != null) return parsed;\n",
            "  }}\n",
            "  throw StateError(\"Mosaic runtime prop '$path' is not a number\");\n",
            "}}\n\n",
            "// ignore: unused_element\n",
            "bool _mosaicDecodeBoolean(Object? value, String path) {{\n",
            "  if (value is bool) return value;\n",
            "  if (value is String) {{\n",
            "    final lowered = value.toLowerCase();\n",
            "    if (lowered == 'true') return true;\n",
            "    if (lowered == 'false') return false;\n",
            "  }}\n",
            "  throw StateError(\"Mosaic runtime prop '$path' is not a boolean\");\n",
            "}}\n\n",
            "// ignore: unused_element\n",
            "Widget _mosaicDecodeWidget(Object? value, String path) {{\n",
            "  if (value is Widget) return value;\n",
            "  throw StateError(\"Mosaic runtime prop '$path' is not a Widget\");\n",
            "}}\n\n",
            "// ignore: unused_element\n",
            "T _mosaicDecodeTyped<T>(Object? value, String path) {{\n",
            "  if (value is T) return value;\n",
            "  throw StateError(\"Mosaic runtime prop '$path' has the wrong type\");\n",
            "}}\n\n",
            "List<T>? mosaicOptionalNestedList<T>(\n",
            "  Map<String, Object?> props,\n",
            "  String name,\n",
            "  MosaicValueDecoder<T> decodeItem,\n",
            ") {{\n",
            "  final value = props[name];\n",
            "  if (value == null) return null;\n",
            "  return _mosaicDecodeList<T>(value, name, decodeItem);\n",
            "}}\n\n",
            "List<T> mosaicRequiredNestedList<T>(\n",
            "  Map<String, Object?> props,\n",
            "  String name,\n",
            "  MosaicValueDecoder<T> decodeItem,\n",
            ") {{\n",
            "  final value = props[name];\n",
            "  if (value == null) {{\n",
            "    throw StateError(\"Mosaic runtime omitted required list prop '$name'\");\n",
            "  }}\n",
            "  return _mosaicDecodeList<T>(value, name, decodeItem);\n",
            "}}\n\n",
            "Widget? mosaicOptionalWidget(Map<String, Object?> props, String name) {{\n",
            "  final value = props[name];\n",
            "  if (value == null) return null;\n",
            "  if (value is Widget) return value;\n",
            "  throw StateError(\"Mosaic runtime prop '$name' is not a Widget\");\n",
            "}}\n\n",
            "T? mosaicOptionalValue<T>(Map<String, Object?> props, String name) {{\n",
            "  final value = props[name];\n",
            "  if (value == null) return null;\n",
            "  if (value is T) return value as T;\n",
            "  throw StateError(\"Mosaic runtime prop '$name' has the wrong type\");\n",
            "}}\n\n",
            "String mosaicRequiredString(Map<String, Object?> props, String name) {{\n",
            "  final value = props[name];\n",
            "  if (value != null) return value.toString();\n",
            "  throw StateError(\"Mosaic runtime omitted required prop '$name'\");\n",
            "}}\n\n",
            "double mosaicRequiredDouble(Map<String, Object?> props, String name) {{\n",
            "  final value = props[name];\n",
            "  if (value is num) return value.toDouble();\n",
            "  if (value is String) {{\n",
            "    final parsed = double.tryParse(value);\n",
            "    if (parsed != null) return parsed;\n",
            "  }}\n",
            "  throw StateError(\"Mosaic runtime prop '$name' is not a number\");\n",
            "}}\n\n",
            "bool mosaicRequiredBoolean(Map<String, Object?> props, String name) {{\n",
            "  final value = props[name];\n",
            "  if (value is bool) return value;\n",
            "  if (value is String) {{\n",
            "    final lowered = value.toLowerCase();\n",
            "    if (lowered == 'true') return true;\n",
            "    if (lowered == 'false') return false;\n",
            "  }}\n",
            "  throw StateError(\"Mosaic runtime prop '$name' is not a boolean\");\n",
            "}}\n\n",
            "List<String> mosaicRequiredStringList(\n",
            "  Map<String, Object?> props,\n",
            "  String name,\n",
            ") {{\n",
            "  final value = props[name];\n",
            "  if (value is! List) {{\n",
            "    throw StateError(\"Mosaic runtime omitted required list prop '$name'\");\n",
            "  }}\n",
            "  return value.map((item) {{\n",
            "    if (item == null) {{\n",
            "      throw StateError(\"Mosaic runtime prop '$name' contains null\");\n",
            "    }}\n",
            "    return item.toString();\n",
            "  }}).toList(growable: false);\n",
            "}}\n\n",
            "List<double> mosaicRequiredDoubleList(\n",
            "  Map<String, Object?> props,\n",
            "  String name,\n",
            ") {{\n",
            "  final value = props[name];\n",
            "  if (value is! List) {{\n",
            "    throw StateError(\"Mosaic runtime omitted required list prop '$name'\");\n",
            "  }}\n",
            "  return value.map((item) {{\n",
            "    if (item is num) return item.toDouble();\n",
            "    if (item is String) {{\n",
            "      final parsed = double.tryParse(item);\n",
            "      if (parsed != null) return parsed;\n",
            "    }}\n",
            "    throw StateError(\"Mosaic runtime prop '$name' contains a non-number\");\n",
            "  }}).toList(growable: false);\n",
            "}}\n\n",
            "List<bool> mosaicRequiredBooleanList(\n",
            "  Map<String, Object?> props,\n",
            "  String name,\n",
            ") {{\n",
            "  final value = props[name];\n",
            "  if (value is! List) {{\n",
            "    throw StateError(\"Mosaic runtime omitted required list prop '$name'\");\n",
            "  }}\n",
            "  return value.map((item) {{\n",
            "    if (item is bool) return item;\n",
            "    if (item is String) {{\n",
            "      final lowered = item.toLowerCase();\n",
            "      if (lowered == 'true') return true;\n",
            "      if (lowered == 'false') return false;\n",
            "    }}\n",
            "    throw StateError(\"Mosaic runtime prop '$name' contains a non-boolean\");\n",
            "  }}).toList(growable: false);\n",
            "}}\n\n",
            "Widget mosaicRequiredWidget(Map<String, Object?> props, String name) {{\n",
            "  final value = props[name];\n",
            "  if (value is Widget) return value;\n",
            "  throw StateError(\"Mosaic runtime prop '$name' is not a Widget\");\n",
            "}}\n\n",
            "T mosaicRequiredValue<T>(Map<String, Object?> props, String name) {{\n",
            "  final value = props[name];\n",
            "  if (value is T) return value;\n",
            "  throw StateError(\"Mosaic runtime prop '$name' has the wrong type\");\n",
            "}}\n"
        ),
        banner = BANNER_DART,
        component_name = component_name,
        root_widget = root_widget,
        host_props_field = host_props_field,
        next_props = next_props,
        assign_host_props = assign_host_props,
        variant_imports = variant_imports,
        layout_root = layout_root,
        layout_selector = layout_selector,
    )
}

fn build_runtime_required_root_widget_constructor(
    component_name: &str,
    slots: &[SlotDecl],
) -> String {
    let mut out = format!("{component_name}(\n");
    for slot in slots {
        let field = to_camel_case_first_lower(&slot.name);
        let value = runtime_required_host_value_for_slot(slot);
        writeln!(out, "            {field}: {value},").unwrap();
    }
    out.push_str("            dispatch: (event) {\n");
    out.push_str(
        "              _queueMosaicResponse(_mosaicHost!.handleEvent(event.mosaicEnvelope));\n",
    );
    out.push_str("            },\n");
    out.push_str("          )");
    out
}

fn runtime_required_host_value_for_slot(slot: &SlotDecl) -> String {
    let slot_name = escape_dart_string(&slot.name);
    if let Some(default) = &slot.default {
        return match default {
            SlotDefault::Text(value) => format!(
                "mosaicOptionalString(_hostProps, \"{slot_name}\") ?? \"{}\"",
                escape_dart_string(value)
            ),
            SlotDefault::Number(value) if value.is_finite() => format!(
                "mosaicOptionalDouble(_hostProps, \"{slot_name}\") ?? {}",
                dart_double_literal(*value)
            ),
            SlotDefault::Number(_) => {
                format!("mosaicOptionalDouble(_hostProps, \"{slot_name}\") ?? 0.0")
            }
            SlotDefault::Bool(value) => {
                format!("mosaicOptionalBoolean(_hostProps, \"{slot_name}\") ?? {value}")
            }
        };
    }
    if !slot.required {
        return match &slot.r#type {
            SlotType::Text | SlotType::Image | SlotType::Color | SlotType::OneOf(_) => {
                format!("mosaicOptionalString(_hostProps, \"{slot_name}\")")
            }
            SlotType::Number => {
                format!("mosaicOptionalDouble(_hostProps, \"{slot_name}\")")
            }
            SlotType::Bool => {
                format!("mosaicOptionalBoolean(_hostProps, \"{slot_name}\")")
            }
            SlotType::List(inner) => match inner.as_ref() {
                ListInnerType::Text | ListInnerType::Image | ListInnerType::Color => {
                    format!("mosaicOptionalStringList(_hostProps, \"{slot_name}\")")
                }
                ListInnerType::Number => {
                    format!("mosaicOptionalDoubleList(_hostProps, \"{slot_name}\")")
                }
                ListInnerType::Bool => {
                    format!("mosaicOptionalBooleanList(_hostProps, \"{slot_name}\")")
                }
                ListInnerType::List(_) => format!(
                    "mosaicOptionalNestedList<{}>(_hostProps, \"{slot_name}\", {})",
                    list_inner_to_dart(inner),
                    dart_list_value_decoder(inner)
                ),
                _ => format!(
                    "mosaicOptionalValue<{}>(_hostProps, \"{slot_name}\")",
                    slot_type_to_dart(&slot.r#type)
                ),
            },
            SlotType::Node => format!("mosaicOptionalWidget(_hostProps, \"{slot_name}\")"),
            SlotType::Component(_) => format!(
                "mosaicOptionalValue<{}>(_hostProps, \"{slot_name}\")",
                slot_type_to_dart(&slot.r#type)
            ),
        };
    }
    match &slot.r#type {
        SlotType::Text | SlotType::Image | SlotType::Color | SlotType::OneOf(_) => {
            format!("mosaicRequiredString(_hostProps, \"{slot_name}\")")
        }
        SlotType::Number => format!("mosaicRequiredDouble(_hostProps, \"{slot_name}\")"),
        SlotType::Bool => format!("mosaicRequiredBoolean(_hostProps, \"{slot_name}\")"),
        SlotType::List(inner) => match inner.as_ref() {
            ListInnerType::Text | ListInnerType::Image | ListInnerType::Color => {
                format!("mosaicRequiredStringList(_hostProps, \"{slot_name}\")")
            }
            ListInnerType::Number => {
                format!("mosaicRequiredDoubleList(_hostProps, \"{slot_name}\")")
            }
            ListInnerType::Bool => {
                format!("mosaicRequiredBooleanList(_hostProps, \"{slot_name}\")")
            }
            ListInnerType::List(_) => format!(
                "mosaicRequiredNestedList<{}>(_hostProps, \"{slot_name}\", {})",
                list_inner_to_dart(inner),
                dart_list_value_decoder(inner)
            ),
            _ => format!(
                "mosaicRequiredValue<{}>(_hostProps, \"{slot_name}\")",
                slot_type_to_dart(&slot.r#type)
            ),
        },
        SlotType::Node => format!("mosaicRequiredWidget(_hostProps, \"{slot_name}\")"),
        SlotType::Component(_) => format!(
            "mosaicRequiredValue<{}>(_hostProps, \"{slot_name}\")",
            slot_type_to_dart(&slot.r#type)
        ),
    }
}

fn build_root_widget_constructor(
    component_name: &str,
    slots: &[SlotDecl],
    slot_values: &HashMap<String, String>,
) -> String {
    let mut out = format!("{component_name}(\n");
    for slot in slots {
        let field = to_camel_case_first_lower(&slot.name);
        let value = host_value_for_slot(slot, slot_values);
        writeln!(out, "            {field}: {value},").unwrap();
    }
    out.push_str("            dispatch: (event) {\n");
    out.push_str(
        "              final response = _mosaicHost?.handleEvent(event.mosaicEnvelope);\n",
    );
    out.push_str("              if (response == null) {\n");
    out.push_str("                debugPrint(\"event: ${event.mosaicEnvelope}\");\n");
    out.push_str("              }\n");
    out.push_str("              _queueMosaicResponse(response);\n");
    out.push_str("            },\n");
    out.push_str("          )");
    out
}

fn host_value_for_slot(slot: &SlotDecl, slot_values: &HashMap<String, String>) -> String {
    let slot_name = escape_dart_string(&slot.name);
    // A fixture wins over the generated sample. Without this a story that sets
    // `variant: danger` still previews the sample's `primary` until a host
    // attaches -- and no host attaches on a component page (#14459).
    let fallback = match slot_values.get(&slot.name) {
        Some(fixture) => dart_literal_for_fixture(&slot.r#type, fixture),
        None => sample_value_for_slot(slot),
    };
    // A text-list fixture (#15428) is passed as the readers' optional
    // fallback. Without one the call keeps its old two-argument form, so
    // output for fixture-less builds is unchanged.
    let list_fallback = slot_values
        .get(&slot.name)
        .filter(|fixture| {
            mosmodel_compiler::fixtures::parse_list_fixture(&slot.r#type, fixture).is_some()
        })
        .map(|_| format!(", {fallback}"))
        .unwrap_or_default();
    match &slot.r#type {
        SlotType::Text | SlotType::Image | SlotType::Color | SlotType::OneOf(_) => {
            format!("mosaicString(_hostProps, \"{slot_name}\", {fallback})")
        }
        SlotType::Number => format!("mosaicDouble(_hostProps, \"{slot_name}\", {fallback})"),
        SlotType::Bool => format!("mosaicBoolean(_hostProps, \"{slot_name}\", {fallback})"),
        SlotType::List(inner) => match inner.as_ref() {
            ListInnerType::Text | ListInnerType::Image | ListInnerType::Color => {
                format!("mosaicStringList(_hostProps, \"{slot_name}\"{list_fallback})")
            }
            ListInnerType::Number => format!("mosaicDoubleList(_hostProps, \"{slot_name}\")"),
            ListInnerType::Bool => format!("mosaicBooleanList(_hostProps, \"{slot_name}\")"),
            // A list of rows -- how every table slot is modelled. Without this
            // it fell to `fallback`, a CONSTANT, so the table rendered empty
            // however many rows the host sent.
            ListInnerType::List(inner)
                if matches!(
                    inner.as_ref(),
                    ListInnerType::Text | ListInnerType::Image | ListInnerType::Color
                ) =>
            {
                format!("mosaicStringListList(_hostProps, \"{slot_name}\"{list_fallback})")
            }
            _ => fallback,
        },
        SlotType::Node | SlotType::Component(_) => {
            format!("mosaicWidget(_hostProps, \"{slot_name}\", {fallback})")
        }
    }
}

fn build_mosaic_host_dart(require_runtime: bool, has_layout_variants: bool) -> String {
    let mut out = String::from(BANNER_DART);
    out.push_str("import 'dart:async';\n\n");
    if require_runtime {
        // The strict sample shell includes opt-in diagnostic call sites even
        // when emitted without the package builder's standard host. Keep that
        // generated main analyzable; native package builds replace this inert
        // placeholder with the real binding.
        out.push_str("void mosaicNativeDiagnostic(String stage, String result) {}\n\n");
    }
    out.push_str("class MosaicHost {\n");
    out.push_str("  const MosaicHost();\n\n");
    out.push_str("  static MosaicHost? load() => null;\n\n");
    if require_runtime {
        out.push_str("  static MosaicHost loadRequired() {\n");
        out.push_str(
            "    throw StateError('native-complete requires the Mosaic Rust application runtime');\n",
        );
        out.push_str("  }\n\n");
    }
    // UI48 ENV4 (§7.8): the native-complete `main.dart` reports the window's
    // environment through `environmentReport` and `reportEnvironment`; a
    // shell with layout variants (§7.9) also chooses its root from
    // `environmentReport`. This placeholder has no runtime to tell and no
    // platform to read, so it answers "nothing to show" and an empty
    // environment (which selects the default layout); the builder replaces
    // it with the standard binding, which reduces and sends.
    if require_runtime || has_layout_variants {
        out.push_str("  static Map<String, String> environmentReport(\n");
        out.push_str("    double width,\n");
        out.push_str("    double height,\n");
        out.push_str("    bool dark, {\n");
        out.push_str("    bool reduceMotion = false,\n");
        out.push_str("  }) => const <String, String>{};\n\n");
    }
    if require_runtime {
        out.push_str(
            "  Map<String, Object?>? reportEnvironment(Map<String, String> environment) => null;\n\n",
        );
    }
    out.push_str("  FutureOr<Map<String, Object?>?> props() => null;\n\n");
    out.push_str(
        "  FutureOr<Map<String, Object?>?> handleEvent(Map<String, Object?> event) => null;\n\n",
    );
    out.push_str("  void setPropsChangedHandler(void Function()? handler) {}\n\n");
    out.push_str("  void dispose() {}\n");
    out.push_str("}\n");
    out
}

fn sample_value_for_slot(slot: &SlotDecl) -> String {
    match &slot.default {
        Some(SlotDefault::Text(value)) => format!("\"{}\"", escape_dart_string(value)),
        Some(SlotDefault::Number(value)) if value.is_finite() => dart_double_literal(*value),
        Some(SlotDefault::Number(_)) => "0.0".to_string(),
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
        SlotType::Number => "0.0".to_string(),
        SlotType::Bool => "false".to_string(),
        SlotType::Image => "\"sample-image\"".to_string(),
        SlotType::Color => "\"#808080\"".to_string(),
        SlotType::Node => "const SizedBox.shrink()".to_string(),
        SlotType::Component(_) => "throw UnimplementedError()".to_string(),
        SlotType::List(_) => "const []".to_string(),
    }
}

/// Render a fixture as a Dart literal of the slot's declared type.
///
/// The fallback is an argument to `mosaicDouble`/`mosaicBoolean`, whose
/// parameters are typed: a number slot emitting `"42"` would not compile.
/// A value that does not parse for its type becomes a quoted string rather
/// than invalid Dart -- rejecting it is fixture validation's job (#14435),
/// and emitting code that fails `flutter analyze` would hide that error
/// behind a build failure in generated output.
fn dart_literal_for_fixture(slot_type: &SlotType, fixture: &str) -> String {
    match slot_type {
        SlotType::Number => match fixture.trim().parse::<f64>() {
            Ok(value) if value.is_finite() => dart_double_literal(value),
            _ => format!("\"{}\"", escape_dart_string(fixture)),
        },
        SlotType::Bool => match fixture.trim() {
            "true" => "true".to_string(),
            "false" => "false".to_string(),
            _ => format!("\"{}\"", escape_dart_string(fixture)),
        },
        // Lists arrive as JSON text (#15428). A shape that does not match the
        // slot keeps the generated sample, so the project still compiles.
        SlotType::List(_) => {
            let strings = |items: &[String]| {
                let cells: Vec<String> = items
                    .iter()
                    .map(|item| format!("\"{}\"", escape_dart_string(item)))
                    .collect();
                format!("<String>[{}]", cells.join(", "))
            };
            match mosmodel_compiler::fixtures::parse_list_fixture(slot_type, fixture) {
                Some(mosmodel_compiler::fixtures::ListFixture::Text(items)) => {
                    format!("const {}", strings(&items))
                }
                Some(mosmodel_compiler::fixtures::ListFixture::TextRows(rows)) => format!(
                    "const <List<String>>[{}]",
                    rows.iter()
                        .map(|row| strings(row))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                None => "const []".to_string(),
            }
        }
        _ => format!("\"{}\"", escape_dart_string(fixture)),
    }
}

fn dart_double_literal(value: f64) -> String {
    let text = value.to_string();
    if text.contains('.') || text.contains('e') || text.contains('E') {
        text
    } else {
        format!("{text}.0")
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

fn build_flutter_readme(pub_name: &str, component_name: &str, require_runtime: bool) -> String {
    if !require_runtime {
        return format!(
        "{BANNER_MD}# {component_name} — Flutter app shell\n\nAuto-generated by `mosaic-compile --backend flutter --emit-project`.\n\n## Prerequisites\n\n- Flutter SDK 3.32+ (run `flutter --version` to check).\n- A device target: iOS simulator, Android emulator, or desktop (`flutter config --enable-macos-desktop` / `--enable-linux-desktop` / `--enable-windows-desktop`).\n\n## Run\n\nChoose the platforms this host will ship, let Flutter add their standard runner files, then build or run normally. Flutter preserves the Mosaic-generated `lib/` sources:\n\n```sh\nflutter create --platforms=macos,windows,linux .\nflutter pub get\nflutter run -d <device-id>   # or `flutter run` to pick interactively\n```\n\n## What's in this directory\n\n| File | Purpose |\n|---|---|\n| `lib/{component_name}.dart` | The Mosaic-compiled component mounted by the app shell. |\n| `pubspec.yaml` | Dart pub manifest. Pinned Flutter + Dart SDKs per UI32 spec §3.6.3. |\n| `lib/main.dart` | MaterialApp shell that mounts `{component_name}(...)`, hydrates slot values from an optional Mosaic host, and forwards Mosaic event envelopes. |\n| `lib/mosaic_host.dart` | Default no-op Mosaic host hook. App packages can overwrite it with a real bridge. |\n| `README.md` | This file. |\n\nDart pub name: `{pub_name}`.\n\n## Editing\n\nEvery shell file carries an AUTO-GENERATED banner. Re-running `mosaic-compile --emit-project` will overwrite them. To customise the shell, remove the banner from a file and rename or relocate it; the next `--emit-project` run will recreate the original at its original name without touching your forked copy.\n"
        );
    }

    format!(
        "{BANNER_MD}# {component_name} — Flutter native-complete app shell\n\nAuto-generated by `mosaic-compile --backend flutter --emit-project --profile native-complete`.\n\nThis shell requires Mosaic's standard Rust application runtime at startup. It waits for the first runtime props envelope before mounting `{component_name}` and never substitutes preview/sample values for missing required props.\n\n## Prerequisites\n\n- Flutter SDK 3.32+ (run `flutter --version` to check).\n- A built Mosaic Rust application library, available through `MOSAIC_APP_LIBRARY` or the platform's conventional `mosaic_app` library name.\n- A device target: iOS simulator, Android emulator, or desktop (`flutter config --enable-macos-desktop` / `--enable-linux-desktop` / `--enable-windows-desktop`).\n\n## Run\n\nChoose the platforms this host will ship, let Flutter add their standard runner files, then build or run normally. Flutter preserves the Mosaic-generated `lib/` sources:\n\n```sh\nflutter create --platforms=macos,windows,linux .\nflutter pub get\nMOSAIC_APP_LIBRARY=/absolute/path/to/libmosaic_app.dylib flutter run -d <device-id>\n```\n\nUse the platform-appropriate library filename on Linux or Windows. Startup fails explicitly when the Rust runtime cannot be loaded or does not provide the required props envelope.\n\n## What's in this directory\n\n| File | Purpose |\n|---|---|\n| `lib/{component_name}.dart` | The Mosaic-compiled component mounted by the app shell. |\n| `pubspec.yaml` | Dart pub manifest. Pinned Flutter + Dart SDKs per UI32 spec §3.6.3. |\n| `lib/main.dart` | Runtime-required MaterialApp shell that waits for Rust-provided props and forwards Mosaic event envelopes. |\n| `lib/mosaic_host.dart` | Mosaic host contract. The package builder installs the standard Dart FFI binding here. |\n| `README.md` | This file. |\n\nDart pub name: `{pub_name}`.\n\n## Editing\n\nEvery shell file carries an AUTO-GENERATED banner. Re-running `mosaic-compile --emit-project` will overwrite them. To customise the shell, remove the banner from a file and rename or relocate it; the next `--emit-project` run will recreate the original at its original name without touching your forked copy.\n"
    )
}

// =====================================================================
// Entry point
// =====================================================================

/// Compile a three-file Mosaic pipeline triple to a Dart Flutter
/// widget source file. See the module doc-comment for the high-level
/// design rationale and the per-primitive lowering table.
pub fn from_pipeline(
    interface: &MosmodelComponent,
    layout: &LayoutDef,
    style: &StyleDef,
) -> Result<PipelineEmitResult, PipelineEmitError> {
    emit_component(interface, layout, style, None)
}

/// The Dart widget class a layout **variant**'s root is named (UI48 §7.9,
/// ENV2): `EngramApp` + `touch` → `EngramAppTouch`. The same rule as
/// Compose's `<Component><Variant>` composable and SwiftUI's
/// `<Component><Variant>View`, so one variant has one name on every
/// backend; `None` for a variant name that could not become part of a Dart
/// identifier.
///
/// ```text
/// variant        widget class (component EngramApp)
/// touch          EngramAppTouch
/// task-list      EngramAppTaskList
/// big_screen     EngramAppBigScreen
/// a--b, a b, é   (refused)
/// ```
pub fn variant_widget_name(component: &str, variant: &str) -> Option<String> {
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

/// Emit one layout **variant** so it can share an app with the default
/// (UI48 §7.9, ENV2).
///
/// The file carries only what differs between layouts:
///
/// - its widget, named by [`variant_widget_name`] (`EngramAppTouch`);
/// - the private helpers its own tree uses (`_MosaicDragScope`,
///   `_MosaicInputController`, ...). A leading underscore makes a Dart
///   name private to its *library* -- its file -- so two files may each
///   declare one without colliding.
///
/// It declares none of the component's interface. The `<C>Event` sealed
/// class and its `<C>Event<Case>` subclasses are the same for every variant
/// (UI30 §2.2 puts the variant on the layout, never the interface), so the
/// default layout's file declares them once and this file imports it:
///
/// ```dart
/// import 'EngramApp.dart';          // EngramAppEvent and its cases
///
/// class EngramAppTouch extends StatelessWidget {
///   final void Function(EngramAppEvent) dispatch;
///   ...
/// }
/// ```
///
/// Dart resolves nothing across files without an import, so the import is
/// what lets the variant dispatch the default's events -- and it is always
/// used, because every widget's `dispatch` field names `<C>Event`. The
/// widget takes exactly the default's constructor arguments (the slots are
/// the interface too), so a shell can build either with the same call.
pub fn from_pipeline_variant(
    interface: &MosmodelComponent,
    layout: &LayoutDef,
    style: &StyleDef,
    variant: &str,
) -> Result<PipelineEmitResult, PipelineEmitError> {
    emit_component(interface, layout, style, Some(variant))
}

/// The PascalCase public names a generated Flutter project's shell already
/// declares, in the files `main.dart` imports beside the variants:
///
/// | file                               | names                                   |
/// |------------------------------------|-----------------------------------------|
/// | `main.dart`                        | `MosaicApp`, `MosaicHostLoader`, `MosaicValueDecoder` |
/// | `mosaic_host.dart`                 | `MosaicHost`, `MosaicRuntimeException`, `MosaicEffectHandler`, `MosaicOpenFlags` |
/// | `mosaic_platform_effects(_core).dart` | `MosaicFileDialogs`, `MosaicFileSelectorDialogs`, `MosaicReplaceQuestion`, `MosaicPlatformEffectHost`, `MosaicHostEffects`, `MosaicPlatformRouter`, `MosaicPhoneDocuments`, `MosaicPhoneDocumentsException` |
///
/// A layout variant's widget must not take one (component `Mosaic` +
/// variant `host` would name `MosaicHost`): `main.dart` imports both, so
/// the name would be ambiguous there. The shell names are pinned here by
/// an emitter test against the generated `main.dart`, and the binding's by
/// a builder test against `mosaic-app-bindings`' templates, so a new public
/// class in either fails a test until it is listed.
pub const SHELL_RESERVED_NAMES: &[&str] = &[
    "MosaicApp",
    "MosaicHostLoader",
    "MosaicValueDecoder",
    "MosaicHost",
    "MosaicRuntimeException",
    "MosaicEffectHandler",
    "MosaicOpenFlags",
    "MosaicFileDialogs",
    "MosaicFileSelectorDialogs",
    "MosaicReplaceQuestion",
    "MosaicPlatformEffectHost",
    "MosaicHostEffects",
    "MosaicPlatformRouter",
    "MosaicPhoneDocuments",
    "MosaicPhoneDocumentsException",
];

/// The public Dart names a variant's widget must not take: the shell's
/// ([`SHELL_RESERVED_NAMES`]) and the ones the default layout's file
/// declares -- the widget, the sealed `<C>Event` and one `<C>Event<Case>`
/// per emit. `Card.event-tap.mll` would name `CardEventTap`, which is the
/// `onTap` event, so the variant file would declare a name its own import
/// already brings in.
fn interface_type_names(component: &str, emits: &[EmitDecl]) -> Vec<String> {
    let mut names: Vec<String> = SHELL_RESERVED_NAMES
        .iter()
        .map(|name| name.to_string())
        .collect();
    names.push(component.to_string());
    names.push(format!("{component}Event"));
    for emit in emits {
        names.push(format!(
            "{component}Event{}",
            pascalize(&strip_on_prefix(&emit.name))
        ));
    }
    names
}

fn emit_component(
    interface: &MosmodelComponent,
    layout: &LayoutDef,
    style: &StyleDef,
    variant: Option<&str>,
) -> Result<PipelineEmitResult, PipelineEmitError> {
    // UI23 §6 rule L2: the names are checked before any other work.
    if interface.component != layout.component_name {
        let (mosmodel, moslayout) = moslayout_compiler::echo_mismatched_names(
            &interface.component,
            &layout.component_name,
        );
        return Err(PipelineEmitError::ComponentNameMismatch {
            mosmodel,
            moslayout,
        });
    }
    // #15464 -- `$` inside an Expr string literal is Dart interpolation.
    let layout = &layout_with_escaped_expr_strings(layout);

    validate_font_sizes(&layout.root, &interface.slots)?;
    let name = &interface.component;
    // The widget class this file declares: the component's own name for the
    // default layout, `<C><Variant>` for a variant (see
    // `from_pipeline_variant`).
    let widget_name = match variant {
        None => name.clone(),
        Some(variant) => {
            let widget = variant_widget_name(name, variant).ok_or_else(|| {
                PipelineEmitError::UnsafeSlotName(format!(
                    "layout variant `{variant}` cannot name a Dart widget class"
                ))
            })?;
            if interface_type_names(name, &interface.emits).contains(&widget) {
                return Err(PipelineEmitError::UnsafeSlotName(format!(
                    "layout variant `{variant}` would name its widget `{widget}`, which \
                     {name}'s default layout or the Flutter shell already declares"
                )));
            }
            widget
        }
    };
    let mut out = String::new();

    // 1. Header: do-not-edit marker + imports.
    writeln!(
        out,
        "// Auto-generated by mosaic-emit-flutter. Do not edit."
    )
    .unwrap();
    let uses_checkbox = layout_contains_tag(&layout.root, "HostCheckbox");
    let uses_radio = layout_contains_tag(&layout.root, "HostRadio");
    let uses_slider = layout_contains_tag(&layout.root, "HostSlider");
    let uses_tooltip = layout_contains_tag(&layout.root, "HostTooltip");
    let uses_drag = layout_contains_tag(&layout.root, "HostDraggable")
        || layout_contains_tag(&layout.root, "HostDropTarget");
    let uses_dialog = layout_contains_native_dialog(&layout.root);
    let uses_path = layout_contains_tag(&layout.root, "Path");
    let uses_multiline_commit = layout_has_multiline_commit(&layout.root);
    // UI85: Flutter has no `gap` argument on Row/Column. The generated
    // helper inserts separators after Dart has evaluated collection-if and
    // collection-for children, so only widgets that actually exist receive
    // space between them.
    let part_styles = build_part_style_map(style, &interface.slots)?;
    let uses_flex_gap = layout_contains_flex_gap(&layout.root, &part_styles);
    if uses_radio {
        writeln!(out, "// ignore_for_file: deprecated_member_use").unwrap();
    }
    if uses_drag {
        // The generated private helper exposes the complete UI35 callback
        // contract even when a particular component binds only a subset.
        // `SemanticsService.announce` is retained for the documented Flutter
        // 3.24 floor; newer SDKs deprecate it in favor of a multi-view API.
        writeln!(
            out,
            "// ignore_for_file: unused_element_parameter, deprecated_member_use"
        )
        .unwrap();
    } else if uses_dialog {
        // #13010: `_MosaicDialogHost.barrierDismissible` is a
        // constructor parameter with a default, exposed for every
        // `HostDialog` even when this particular file's authored
        // layout(s) never set `dismiss-on-backdrop: false` -- same
        // "shared helper exposes the complete contract" shape as the
        // drag helper above, just for a different lint trigger.
        writeln!(out, "// ignore_for_file: unused_element_parameter").unwrap();
    }
    writeln!(
        out,
        "import 'package:flutter/material.dart' hide Checkbox, Radio, Slider, Tooltip;"
    )
    .unwrap();
    let mut material_aliases = Vec::new();
    if uses_checkbox {
        material_aliases.push("Checkbox");
    }
    if uses_radio {
        material_aliases.push("Radio");
    }
    if uses_slider {
        material_aliases.push("Slider");
    }
    if uses_tooltip {
        material_aliases.push("Tooltip");
    }
    if !material_aliases.is_empty() {
        writeln!(
            out,
            "import 'package:flutter/material.dart' as material show {};",
            material_aliases.join(", ")
        )
        .unwrap();
    }
    // `LogicalKeyboardKey` (a text area's commit chords) and the drag
    // runtime's clipboard/haptics both live in services.
    if uses_drag || uses_multiline_commit {
        writeln!(out, "import 'package:flutter/services.dart';").unwrap();
    }
    if uses_drag {
        writeln!(out, "import 'package:flutter/semantics.dart';").unwrap();
    }
    // A variant takes the component's interface from the default layout's
    // file, which sits beside it (flat in the package, and in `lib/` of a
    // project), rather than declaring a second copy.
    if variant.is_some() {
        writeln!(out, "import '{name}.dart';").unwrap();
    }
    writeln!(out).unwrap();

    // 2. Event union — sealed base class + one subclass per emit. Only in
    //    the default layout's file; a variant imports it (see above).
    if variant.is_none() {
        out.push_str(&emit_event_union(name, &interface.emits)?);
        writeln!(out).unwrap();
    }
    if uses_drag {
        out.push_str(&emit_drag_helpers());
        writeln!(out).unwrap();
    }
    if uses_dialog {
        out.push_str(&emit_dialog_helper());
        writeln!(out).unwrap();
    }
    if uses_path {
        out.push_str(&emit_path_helpers());
        writeln!(out).unwrap();
    }
    if uses_flex_gap {
        out.push_str(&emit_flex_gap_helper());
        writeln!(out).unwrap();
    }

    if layout_contains_tag(&layout.root, "HostInput") || layout_contains_tag(&layout.root, "Input")
    {
        out.push_str(INPUT_CONTROLLER_HELPER);
    }
    if uses_multiline_commit {
        out.push_str(COMMIT_CHORDS_HELPER);
    }

    // 3. The widget class itself.
    out.push_str(&emit_widget_class(
        name,
        &widget_name,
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

fn layout_contains_tag(node: &LayoutNode, tag: &str) -> bool {
    node.tag == tag
        || node
            .children
            .iter()
            .any(|child| layout_contains_tag(child, tag))
}

/// Whether a native drag/drop body lowers to a `Column` child list rather
/// than one direct child.
///
/// This predicate deliberately mirrors the two `Container` writers. The
/// lightweight writer needs a list for every authored multi-child body and
/// for a lone `For`, whose collection spread can evaluate to many widgets.
/// The decorated writer has one narrower case: a leading `If` plus its
/// optional `Else`, with no following child, lowers directly to one ternary
/// widget. A later ordinary child makes the body a real list again. Keeping
/// that distinction here prevents generated Dart from calling
/// `_mosaicWithGap` without emitting its definition.
fn drag_body_lowers_to_child_list(
    node: &LayoutNode,
    part_styles: &HashMap<String, String>,
) -> bool {
    if !matches!(node.tag.as_str(), "HostDraggable" | "HostDropTarget") || node.children.is_empty()
    {
        return false;
    }

    let uses_styled_box = node.part_name.as_deref().is_some_and(|part| {
        let style_props = part_styles.get(part).map(String::as_str).unwrap_or("");
        part_has_decoration(style_props)
            || node_has_state_when(node)
            || part_has_slot_state(part, part_styles)
    });
    let leading_if_is_entire_body = node.children[0].tag == "If"
        && (node.children.len() == 1
            || (node.children.len() == 2 && node.children[1].tag == "Else"));

    if uses_styled_box && leading_if_is_entire_body {
        return false;
    }

    node.children.len() > 1 || node.children[0].tag == "For"
}

/// Whether this tree contains a non-empty Flutter child list with an authored
/// `gap` that lowers through `_mosaicWithGap`.
///
/// Non-wrapping `Row` and `Column` receive UI85 spacing through the helper. A
/// wrapping `Row` lowers to `Wrap` and uses its native `spacing` /
/// `runSpacing` arguments instead. `HostDraggable` and `HostDropTarget` have
/// vertical content bodies, so their evaluated multi-child lists use the same
/// helper. A `Stack` is an overlay, and a multi-child `Box` happens to use an
/// internal Column only as a lowering detail; giving either one flex gap
/// semantics would turn an unsupported declaration into the wrong layout.
fn layout_contains_flex_gap(node: &LayoutNode, part_styles: &HashMap<String, String>) -> bool {
    let own_props = node
        .part_name
        .as_deref()
        .and_then(|part| part_styles.get(part))
        .map(|props| parse_style_props(props));
    let is_wrapping_row = node.tag == "Row"
        && own_props.as_ref().is_some_and(|props| {
            props
                .get("flex-wrap")
                .is_some_and(|value| value.trim().trim_matches('"') == "wrap")
        });
    let has_flex_children = !node.children.is_empty()
        && matches!(node.tag.as_str(), "Row" | "Column")
        && !is_wrapping_row;
    let has_drag_body_children = drag_body_lowers_to_child_list(node, part_styles);
    let own_gap = (has_flex_children || has_drag_body_children)
        && own_props
            .as_ref()
            .is_some_and(|props| props.contains_key("gap"));
    own_gap
        || node
            .children
            .iter()
            .any(|child| layout_contains_flex_gap(child, part_styles))
}

/// #13010: like [`layout_contains_tag`] for `"HostDialog"`, but only
/// counts a node that actually lowers to `_MosaicDialogHost` (i.e.
/// [`host_dialog_has_native_semantics`] is true for it). A file whose
/// only `HostDialog` is `modal: false` must not pay for the shared
/// helper class it never instantiates.
fn layout_contains_native_dialog(node: &LayoutNode) -> bool {
    (node.tag == "HostDialog" && host_dialog_has_native_semantics(node))
        || node.children.iter().any(layout_contains_native_dialog)
}

// =====================================================================
// Section emitters
// =====================================================================

/// Emit the event-union: a sealed Dart base class plus one subclass
/// per declared emit. Mirrors the React emitter's discriminated-union
/// idea — Dart's `sealed` keyword (3.0+) gives the same exhaustive-
/// match contract.
///
/// Example (component `Grid`, emits `onNavigate(row: number, col: number)`):
///
/// ```dart
/// sealed class GridEvent {
///   const GridEvent();
/// }
/// class GridEventNavigate extends GridEvent {
///   final num row;
///   final num col;
///   const GridEventNavigate({required this.row, required this.col});
/// }
/// ```
///
/// Zero-emit components still produce a base class — host code that
/// `extends GridEvent` for future events should compile cleanly today.
fn emit_event_union(component: &str, emits: &[EmitDecl]) -> Result<String, PipelineEmitError> {
    let mut out = String::new();
    writeln!(out, "sealed class {component}Event {{").unwrap();
    writeln!(out, "  const {component}Event();").unwrap();
    writeln!(out, "  String get mosaicName;").unwrap();
    writeln!(
        out,
        "  Map<String, Object?> get mosaicPayload => const {{}};"
    )
    .unwrap();
    writeln!(
        out,
        "  Map<String, Object?> get mosaicEnvelope => {{'event': mosaicName, ...mosaicPayload}};"
    )
    .unwrap();
    writeln!(out, "}}").unwrap();

    for e in emits {
        let case_name = pascalize(&strip_on_prefix(&e.name));
        validate_emit_name(&case_name)?;
        let class_name = format!("{component}Event{case_name}");
        writeln!(out).unwrap();
        writeln!(out, "class {class_name} extends {component}Event {{").unwrap();
        for p in &e.params {
            let field = to_camel_case_first_lower(&p.name);
            validate_slot_or_field_name(&field)?;
            let dart_type = payload_to_dart_type(&p.r#type);
            writeln!(out, "  final {dart_type} {field};").unwrap();
        }
        // Const constructor with named-required parameters.
        if e.params.is_empty() {
            writeln!(out, "  const {class_name}();").unwrap();
        } else {
            writeln!(out, "  const {class_name}({{").unwrap();
            for p in &e.params {
                let field = to_camel_case_first_lower(&p.name);
                writeln!(out, "    required this.{field},").unwrap();
            }
            writeln!(out, "  }});").unwrap();
        }
        writeln!(out, "  @override").unwrap();
        writeln!(
            out,
            "  String get mosaicName => \"{}\";",
            escape_dart_string(&e.name)
        )
        .unwrap();
        if !e.params.is_empty() {
            let payload_entries = e
                .params
                .iter()
                .map(|p| {
                    let field = to_camel_case_first_lower(&p.name);
                    format!("'{}': {field}", escape_dart_string(&field))
                })
                .collect::<Vec<_>>()
                .join(", ");
            writeln!(out, "  @override").unwrap();
            writeln!(
                out,
                "  Map<String, Object?> get mosaicPayload => {{{payload_entries}}};"
            )
            .unwrap();
        }
        writeln!(out, "}}").unwrap();
    }

    Ok(out)
}

/// Emit the package-independent Flutter drag/drop runtime used by generated
/// components. Pointer and keyboard releases both call `accept`, so the
/// proposal payload and accepted outcome cannot diverge. The scope is mounted
/// once per generated component instance, which keeps keyboard target
/// enumeration out of sibling or nested component instances.
fn emit_drag_helpers() -> String {
    r#"class _MosaicDragData {
  const _MosaicDragData({required this.key, required this.kind, required this.label});

  final String key;
  final String kind;
  final String label;
}

class _MosaicDragScope extends StatefulWidget {
  const _MosaicDragScope({required this.child});

  final Widget child;

  static _MosaicDragScopeState of(BuildContext context) {
    final host = context.dependOnInheritedWidgetOfExactType<_MosaicDragScopeHost>();
    assert(host != null, 'Mosaic drag primitives require a component drag scope');
    return host!.state;
  }

  @override
  State<_MosaicDragScope> createState() => _MosaicDragScopeState();
}

class _MosaicDragScopeHost extends InheritedWidget {
  const _MosaicDragScopeHost({required this.state, required super.child});

  final _MosaicDragScopeState state;

  @override
  bool updateShouldNotify(_MosaicDragScopeHost oldWidget) => false;
}

class _MosaicDragScopeState extends State<_MosaicDragScope> {
  final List<_MosaicDropTargetState> _targets = <_MosaicDropTargetState>[];
  _MosaicDragData? _active;
  void Function(bool dropped)? _onDragEnd;
  _MosaicDropTargetState? _activeTarget;

  void register(_MosaicDropTargetState target) {
    if (!_targets.contains(target)) _targets.add(target);
  }

  void unregister(_MosaicDropTargetState target) {
    _targets.remove(target);
    if (identical(_activeTarget, target)) _activeTarget = null;
  }

  void announce(String message) {
    SemanticsService.announce(message, Directionality.of(context));
  }

  void grab(
    _MosaicDragData data,
    VoidCallback? onDragStart,
    void Function(bool dropped)? onDragEnd,
  ) {
    if (_active != null) return;
    _active = data;
    _onDragEnd = onDragEnd;
    _activeTarget = null;
    onDragStart?.call();
    announce('Grabbed ${data.label}. Use arrow keys to choose a target, then press Space or Enter to drop.');
  }

  List<_MosaicDropTargetState> get _eligibleTargets {
    final data = _active;
    if (data == null) return const <_MosaicDropTargetState>[];
    return _targets.where((target) => target.accepts(data)).toList(growable: false);
  }

  void step(int delta) {
    final data = _active;
    final targets = _eligibleTargets;
    if (data == null || targets.isEmpty) {
      announce('No available drop targets.');
      return;
    }
    final previous = _activeTarget;
    var targetIndex = previous == null ? -1 : targets.indexOf(previous);
    targetIndex = (targetIndex + delta) % targets.length;
    if (targetIndex < 0) targetIndex += targets.length;
    final next = targets[targetIndex];
    if (!identical(previous, next)) {
      previous?.leave(data);
      next.enter(data);
    }
    next.hover(data, 'into');
    _activeTarget = next;
    announce('Move to ${next.widget.targetKey}, position ${targetIndex + 1} of ${targets.length}.');
  }

  bool drop() {
    final data = _active;
    final target = _activeTarget;
    if (data == null || target == null || !target.accepts(data)) return false;
    target.accept(data, 'into');
    _finish(true);
    return true;
  }

  void cancel() {
    final data = _active;
    if (data == null) return;
    _activeTarget?.leave(data);
    announce('Cancelled drag.');
    _finish(false);
  }

  void _finish(bool dropped) {
    final onDragEnd = _onDragEnd;
    _active = null;
    _onDragEnd = null;
    _activeTarget = null;
    onDragEnd?.call(dropped);
  }

  @override
  Widget build(BuildContext context) =>
      _MosaicDragScopeHost(state: this, child: widget.child);
}

class _MosaicDraggable extends StatelessWidget {
  const _MosaicDraggable({
    required this.data,
    required this.disabled,
    required this.child,
    this.onDragStart,
    this.onDragEnd,
  });

  final _MosaicDragData data;
  final bool disabled;
  final Widget child;
  final VoidCallback? onDragStart;
  final void Function(bool dropped)? onDragEnd;

  void _toggle(BuildContext context) {
    final scope = _MosaicDragScope.of(context);
    if (scope._active == null) {
      scope.grab(data, onDragStart, onDragEnd);
    } else if (!scope.drop()) {
      scope.cancel();
    }
  }

  KeyEventResult _onKey(BuildContext context, KeyEvent event) {
    if (event is! KeyDownEvent) return KeyEventResult.ignored;
    final scope = _MosaicDragScope.of(context);
    final key = event.logicalKey;
    if (key == LogicalKeyboardKey.escape && scope._active != null) {
      scope.cancel();
      return KeyEventResult.handled;
    }
    if (disabled) return KeyEventResult.ignored;
    if (key == LogicalKeyboardKey.space || key == LogicalKeyboardKey.enter) {
      _toggle(context);
      return KeyEventResult.handled;
    }
    if (scope._active != null &&
        (key == LogicalKeyboardKey.arrowDown || key == LogicalKeyboardKey.arrowRight)) {
      scope.step(1);
      return KeyEventResult.handled;
    }
    if (scope._active != null &&
        (key == LogicalKeyboardKey.arrowUp || key == LogicalKeyboardKey.arrowLeft)) {
      scope.step(-1);
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) {
    final scope = _MosaicDragScope.of(context);
    final semanticChild = Semantics(
      button: true,
      label: 'Draggable ${data.label}. Press Space or Enter to grab.',
      onTap: disabled && scope._active == null ? null : () => _toggle(context),
      child: child,
    );
    return Focus(
      canRequestFocus: !disabled,
      onKeyEvent: (node, event) => _onKey(context, event),
      child: Draggable<_MosaicDragData>(
        data: data,
        maxSimultaneousDrags: disabled ? 0 : 1,
        onDragStarted: () {
          onDragStart?.call();
          scope.announce('Grabbed ${data.label}.');
        },
        onDragEnd: (details) {
          onDragEnd?.call(details.wasAccepted);
          if (!details.wasAccepted) scope.announce('Cancelled drag.');
        },
        feedback: Material(
          type: MaterialType.transparency,
          child: Opacity(opacity: 0.8, child: child),
        ),
        childWhenDragging: Opacity(opacity: 0.45, child: semanticChild),
        child: semanticChild,
      ),
    );
  }
}

class _MosaicDropTarget extends StatefulWidget {
  const _MosaicDropTarget({
    required this.targetKey,
    required this.disabled,
    required this.child,
    this.acceptsKinds,
    this.onDragEnter,
    this.onDragLeave,
    this.onDropHover,
    this.onDrop,
  });

  final String targetKey;
  final bool disabled;
  final List<String>? acceptsKinds;
  final Widget child;
  final void Function(_MosaicDragData data)? onDragEnter;
  final void Function(_MosaicDragData data)? onDragLeave;
  final void Function(_MosaicDragData data, String position)? onDropHover;
  final void Function(_MosaicDragData data, String position)? onDrop;

  @override
  State<_MosaicDropTarget> createState() => _MosaicDropTargetState();
}

class _MosaicDropTargetState extends State<_MosaicDropTarget> {
  _MosaicDragScopeState? _scope;
  String _position = 'into';

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final next = _MosaicDragScope.of(context);
    if (!identical(_scope, next)) {
      _scope?.unregister(this);
      _scope = next;
      next.register(this);
    }
  }

  @override
  void dispose() {
    _scope?.unregister(this);
    super.dispose();
  }

  bool accepts(_MosaicDragData data) =>
      !widget.disabled &&
      (widget.acceptsKinds == null || widget.acceptsKinds!.contains(data.kind));

  String _positionFor(Offset globalOffset) {
    final renderObject = context.findRenderObject();
    if (renderObject is! RenderBox || renderObject.size.height <= 0) return 'into';
    final ratio = renderObject.globalToLocal(globalOffset).dy / renderObject.size.height;
    return ratio < 1 / 3 ? 'before' : ratio > 2 / 3 ? 'after' : 'into';
  }

  void accept(_MosaicDragData data, String position) {
    if (!accepts(data)) return;
    widget.onDrop?.call(data, position);
    _scope?.announce('Dropped ${data.label} on ${widget.targetKey}.');
  }

  void enter(_MosaicDragData data) => widget.onDragEnter?.call(data);

  void leave(_MosaicDragData data) => widget.onDragLeave?.call(data);

  void hover(_MosaicDragData data, String position) {
    _position = position;
    widget.onDropHover?.call(data, position);
  }

  @override
  Widget build(BuildContext context) {
    return DragTarget<_MosaicDragData>(
      onWillAcceptWithDetails: (details) {
        final accepted = accepts(details.data);
        if (accepted) enter(details.data);
        return accepted;
      },
      onMove: (details) {
        if (!accepts(details.data)) return;
        hover(details.data, _positionFor(details.offset));
      },
      onLeave: (data) {
        if (data != null) leave(data);
      },
      onAcceptWithDetails: (details) => accept(details.data, _position),
      builder: (context, candidateData, rejectedData) => Semantics(
        container: true,
        label: 'Drop target ${widget.targetKey}',
        child: widget.child,
      ),
    );
  }
}
"#
    .to_string()
}

/// Emit the `StatelessWidget` class: fields for every slot, a
/// `dispatch` field (always present, matches React's required prop),
/// a const constructor with named-required parameters, and the
/// `build` method returning the widget tree.
/// One member of a synthesized radio group (`#13007`): the Dart boolean
/// expression that is `true` while this member is the selected one, and
/// the Dart expression for the value it represents.
struct RadioGroupMember {
    checked_expr: String,
    value_expr: String,
}

/// Walks the whole component tree bucketing `HostRadio` nodes by their
/// literal `group: "..."` value (`#13007`). A member is only included
/// when its `checked:` prop resolves to a real boolean expression (via
/// [`bool_prop_expression`]) — without that, there's no way to know
/// which member should be selected in the synthesized `groupValue`
/// chain, so such a radio is silently excluded from grouping and keeps
/// the pre-#13007 per-radio-independent behavior. A `slot:`-bound
/// `group` can't be bucketed at compile time and is never collected
/// here either.
fn collect_radio_group_members(
    node: &LayoutNode,
    groups: &mut HashMap<String, Vec<RadioGroupMember>>,
) -> Result<(), PipelineEmitError> {
    if node.tag == "HostRadio" {
        if let Some(key) = find_string_prop(node, "group") {
            if let Some(checked_expr) = bool_prop_expression(node, "checked")? {
                let value_expr = if let Some(s) = find_string_prop(node, "value") {
                    format!("\"{}\"", escape_dart_string(s))
                } else if let Some(slot) = find_slot_ref_prop(node, "value") {
                    let camel = to_camel_case_first_lower(slot);
                    validate_slot_or_field_name(&camel)?;
                    camel
                } else {
                    "\"\"".to_string()
                };
                groups
                    .entry(key.to_string())
                    .or_default()
                    .push(RadioGroupMember {
                        checked_expr,
                        value_expr,
                    });
            }
        }
    }
    for child in &node.children {
        collect_radio_group_members(child, groups)?;
    }
    Ok(())
}

/// The shared `groupValue` Dart expression for a synthesized radio
/// group (`#13007`): a nested ternary resolving to whichever member's
/// `checked_expr` is true, `null` if none are. Flutter's `Radio<T>`
/// computes its own checked state as `value == groupValue` — every
/// member of the group emits this SAME expression, so only one can ever
/// compare equal, giving real native mutual exclusion without any
/// ancestor widget or ceremony beyond what `Radio<T>` already supports
/// on the repo's currently-pinned Flutter SDK floor (the newer
/// `RadioGroup<T>` ancestor widget needs Flutter 3.35+; this achieves
/// the same exclusivity guarantee using the classic, still-fully-
/// supported `groupValue`/`onChanged` API).
fn radio_group_value_chain(members: &[RadioGroupMember]) -> String {
    members.iter().rev().fold("null".to_string(), |acc, m| {
        format!("{} ? {} : ({})", m.checked_expr, m.value_expr, acc)
    })
}

/// The set of literal `group:` values that get a synthesized shared
/// `groupValue` anywhere in this component (`#13007`) — i.e. every key
/// with 2+ resolvable members per [`collect_radio_group_members`].
/// Package capability analysis calls this so strict-profile reporting
/// cannot drift from `emit_host_radio`'s actual lowering. Errors from
/// an unsafe identifier propagate as "no groups" here rather than
/// failing the analysis outright — the same error surfaces (and does
/// fail the build) when the component is actually emitted.
pub fn radio_groups_with_native_semantics(root: &LayoutNode) -> HashSet<String> {
    let mut groups: HashMap<String, Vec<RadioGroupMember>> = HashMap::new();
    if collect_radio_group_members(root, &mut groups).is_err() {
        return HashSet::new();
    }
    groups
        .into_iter()
        .filter(|(_, members)| members.len() >= 2)
        .map(|(group, _)| group)
        .collect()
}

/// `component` names the interface -- the `<C>Event` types the tree
/// dispatches -- and `widget_name` the class declared here: the same name
/// for the default layout, `<C><Variant>` for a variant (UI48 §7.9).
fn emit_widget_class(
    component: &str,
    widget_name: &str,
    slots: &[SlotDecl],
    emits: &[EmitDecl],
    layout_root: &LayoutNode,
    part_styles: &HashMap<String, String>,
) -> Result<String, PipelineEmitError> {
    let mut out = String::new();
    writeln!(out, "class {widget_name} extends StatelessWidget {{").unwrap();

    // 1. Fields — one `final` per slot, plus dispatch.
    for s in slots {
        let field = to_camel_case_first_lower(&s.name);
        validate_slot_or_field_name(&field)?;
        let dart_type = slot_type_to_dart(&s.r#type);
        // A MIL default makes the native field non-null while keeping the
        // named argument optional. Truly optional hand-built IR without a
        // default remains nullable.
        let nullable = !s.required && s.default.is_none();
        let suffix = if nullable { "?" } else { "" };
        writeln!(out, "  final {dart_type}{suffix} {field};").unwrap();
    }
    writeln!(out, "  final void Function({component}Event) dispatch;").unwrap();

    // 2. Constructor.
    writeln!(out).unwrap();
    writeln!(out, "  const {widget_name}({{").unwrap();
    writeln!(out, "    super.key,").unwrap();
    for s in slots {
        let field = to_camel_case_first_lower(&s.name);
        let prefix = if s.required { "required " } else { "" };
        let default = s
            .default
            .as_ref()
            .map(|_| format!(" = {}", sample_value_for_slot(s)))
            .unwrap_or_default();
        writeln!(out, "    {prefix}this.{field}{default},").unwrap();
    }
    writeln!(out, "    required this.dispatch,").unwrap();
    writeln!(out, "  }});").unwrap();

    // #13007: collect radio-group membership once, up front, so
    // `emit_host_radio` (deep in the recursive walk) can synthesize a
    // shared `groupValue` for any group with 2+ resolvable members.
    let mut radio_groups: HashMap<String, Vec<RadioGroupMember>> = HashMap::new();
    collect_radio_group_members(layout_root, &mut radio_groups)?;
    radio_groups.retain(|_, members| members.len() >= 2);

    let mut tree = emit_widget_tree(
        layout_root,
        6,
        part_styles,
        component,
        emits,
        TableCtx {
            radio_group_members: Some(&radio_groups),
            // The component root is given the window's finite viewport.
            // `bool::default()` is false, which would make every root
            // unbounded and suppress flex everywhere.
            width_bounded: true,
            height_bounded: true,
            ..TableCtx::default()
        },
    )?;

    if layout_contains_tag(layout_root, "HostDraggable")
        || layout_contains_tag(layout_root, "HostDropTarget")
    {
        let nested = tree
            .trim_end()
            .lines()
            .map(|line| format!("    {line}"))
            .collect::<Vec<_>>()
            .join("\n");
        tree = format!("      _MosaicDragScope(\n        child:\n{nested},\n      )\n");
    }

    // Mosaic conditions use value truthiness, while Dart requires a
    // statically-typed bool. Keep the conversion on the generated widget so
    // multiple emitted component files cannot introduce a top-level helper
    // collision. Emit it only for a tree that uses it so otherwise-clean
    // package exports do not carry an unused private member warning.
    if tree.contains("_mosaicTruthy(") {
        writeln!(out).unwrap();
        writeln!(out, "  bool _mosaicTruthy(Object? value) {{").unwrap();
        writeln!(out, "    if (value == null) return false;").unwrap();
        writeln!(out, "    if (value is bool) return value;").unwrap();
        writeln!(out, "    if (value is num) return value != 0;").unwrap();
        writeln!(out, "    if (value is String) return value.isNotEmpty;").unwrap();
        writeln!(out, "    if (value is Iterable) return value.isNotEmpty;").unwrap();
        writeln!(out, "    if (value is Map) return value.isNotEmpty;").unwrap();
        writeln!(out, "    return true;").unwrap();
        writeln!(out, "  }}").unwrap();
    }

    if tree.contains("_mosaicFontSize(") {
        writeln!(out, "  static double? _mosaicFontSize(Object? value) =>").unwrap();
        writeln!(
            out,
            "      value is num && value.isFinite && value > 0 ? value.toDouble() : null;"
        )
        .unwrap();
    }

    // 3. build method.
    writeln!(out).unwrap();
    writeln!(out, "  @override").unwrap();
    writeln!(out, "  Widget build(BuildContext context) {{").unwrap();
    writeln!(out, "    return").unwrap();
    out.push_str(&tree);
    // Trim trailing newline before adding the closing `;`.
    if out.ends_with('\n') {
        out.pop();
    }
    writeln!(out, ";").unwrap();
    writeln!(out, "  }}").unwrap();
    writeln!(out, "}}").unwrap();

    Ok(out)
}

// =====================================================================
// Table context — column-widths threading + cell-position tracking
// =====================================================================

/// Threaded down the widget walker so cell-position widgets pick up the
/// right `width:` and parents know whether to *spread* a `For` child
/// into their `children: [...]` list (orientation-correct) instead of
/// nesting a standalone `Column`.
///
/// Two facts travel together:
///
///   * `column_widths_slot` — the camelCased name of the host's
///     column-widths array (`columnWidths`), discovered at `HostTable`
///     entry from the `HostTableColGroup > For (each: slot: …) { Col }`
///     shape.  Cells index into it (`columnWidths[c]`) to render at a
///     stable column width.  Mirrors the SwiftUI backend's
///     `TableContext` (PR #4393 lineage).
///   * `cell_index` — set to the enclosing cell-position `For`'s index
///     binding (`c` for body cells, `ch` for header cells) while that
///     `For`'s body is being emitted, so the cell's `Container` can use
///     `columnWidths[<cell_index>]`.
///
/// `Copy` so it threads by value with zero ceremony.  The default
/// (`None`/`None`) is the non-table case — every existing single-shot
/// emit path keeps working unchanged.
#[derive(Clone, Copy, Default)]
struct TableCtx<'a> {
    column_widths_slot: Option<&'a str>,
    cell_index: Option<&'a str>,
    /// Nearest enclosing `For` row binding. Buttons inside toolkit rows
    /// use this to dispatch the selected item without each backend
    /// inventing a separate row-selection primitive.
    for_item: Option<&'a str>,
    /// Nearest enclosing `For` index binding. Number-typed button emits
    /// use this when the interface declares a single numeric payload.
    for_index: Option<&'a str>,
    /// The table's own (`sheet`) part base text colour / font, threaded
    /// so cells fall back to the sheet's `color` / `font-family` /
    /// `font-size` instead of `null`. Each is the already-lowered Dart
    /// expression (`const Color(0xFFCCCCCC)`) or family/size literal.
    /// #15166 -- the `TextStyle(..)` ARGUMENTS the enclosing styled box is
    /// about to apply via `DefaultTextStyle.merge`.
    ///
    /// A Flutter `TextField` does NOT inherit `DefaultTextStyle` the way a
    /// `Text` does -- it falls back to the Material theme -- so an input
    /// authoring `font: inherit` had no way to follow the text around it,
    /// and the grid's inline editor sat 4px taller than its display row
    /// rather than the 1px an explicit font reaches.
    ///
    /// Threaded rather than resolved at the input, because only the
    /// enclosing box knows what it merged. `DefaultTextStyle.of(context)`
    /// cannot substitute: the `context` in scope at the input is the
    /// widget's own, which sits ABOVE the merge the emitter just wrote.
    inherited_text_style: Option<&'a str>,
    sheet_text_color: Option<&'a str>,
    sheet_font_family: Option<&'a str>,
    sheet_font_size: Option<&'a str>,
    /// Numeric table typography, scoped through containers and For bodies.
    table_font_size: Option<&'a str>,
    /// True only while emitting a widget that is a direct child of a
    /// `Row`. Flutter text fields require a finite horizontal constraint,
    /// so direct row inputs lower through `Expanded`.
    direct_row_child: bool,
    /// True when the immediate `Row` can legally host `Expanded`/`Flexible`
    /// children. A `Row` that is itself a non-flex child of another `Row` is
    /// laid out with unbounded width and must keep its children non-flex.
    direct_row_accepts_flex: bool,
    /// The sibling-aware parent has committed to the one `Expanded` wrapper
    /// that represents this leaf's percentage width. HostInput uses this to
    /// avoid adding its own fallback `Expanded` around the TextField.
    fill_width_owned_by_parent: bool,
    /// True only while emitting a direct child of a bounded `Wrap`. Percentage
    /// widths in that position become `FractionallySizedBox` constraints.
    direct_wrap_child: bool,
    /// True only while emitting a direct child of a height-bounded `Column`.
    /// Such children may safely honor `flex-grow` through `Expanded`.
    direct_column_child: bool,
    direct_column_accepts_flex: bool,
    /// How many enclosing `HostNavigationSplit`s with `collapse: auto` this
    /// widget sits inside (#15851). Each one emits its children TWICE — once
    /// for the regular-width `Row`, once for the compact `Drawer` — so nesting
    /// multiplies output as 2^depth. Counted so the emitter can refuse a nest
    /// deep enough to exhaust memory; see [`MAX_DUPLICATING_SPLIT_DEPTH`].
    duplicating_split_depth: u32,
    /// Whether this widget's own width is bounded (#14857).
    ///
    /// Distinct from `direct_row_accepts_flex`, which asks only about the
    /// immediate parent. Unboundedness propagates: a non-flex `Row` child is
    /// measured unbounded, and so is everything beneath it until something
    /// re-bounds the width. A flexible child under an unbounded constraint is
    /// a runtime assertion, not a layout quirk.
    width_bounded: bool,
    /// Whether this occurrence receives a finite vertical constraint. A
    /// non-flex child of a Column is measured with unbounded height, while a
    /// root, fixed-height node, Row child, or Expanded child remains bounded.
    height_bounded: bool,
    /// Whole-component radio-group membership (`#13007`), computed once
    /// in `emit_widget_class` via [`collect_radio_group_members`] and
    /// threaded unchanged through every recursive call — `emit_host_radio`
    /// looks up its own node's `group:` value here to decide whether to
    /// synthesize a shared `groupValue`.
    radio_group_members: Option<&'a HashMap<String, Vec<RadioGroupMember>>>,
    /// True only while emitting a widget that is a direct child of a
    /// `Stack`. UI39's `Path` `kind: circle` needs this to decide
    /// whether wrapping itself in `Positioned(left:, top:, ...)` is
    /// legal — `Positioned` only type-checks as a direct `Stack` child
    /// in Flutter, unlike WinUI's `Margin`-based offset (valid in any
    /// panel) or QML's implicit-`Item` `x`/`y` (valid in any non-Layout
    /// parent). Mirrors `direct_row_child`'s existing threading shape.
    direct_stack_child: bool,
}

/// Scan a `HostTable`'s children for the
/// `HostTableColGroup > For (each: slot: <name>) { Col … }` shape and
/// return the camelCased column-widths slot name.  `None` when the
/// table has no such col-group (cells then size to content, matching
/// the pre-fix behaviour).  Structural twin of the SwiftUI backend's
/// `extract_table_context`.
fn extract_column_widths_slot(host_table: &LayoutNode) -> Option<String> {
    for child in &host_table.children {
        if child.tag != "HostTableColGroup" {
            continue;
        }
        for cg_child in &child.children {
            if cg_child.tag != "For" {
                continue;
            }
            // The For body must contain a `Col` (the colgroup cell tag).
            if !cg_child.children.iter().any(|n| n.tag == "Col") {
                continue;
            }
            if let Some(slot) = find_slot_ref_prop(cg_child, "each") {
                let camel = to_camel_case_first_lower(slot);
                if is_safe_dart_identifier(&camel) {
                    return Some(camel);
                }
            }
        }
    }
    None
}

/// The native Flutter table lowering deliberately accepts the canonical
/// UI31/Grid shape rather than pretending every arbitrary HostTable tree can
/// be represented by `DataTable`:
///
/// ```text
/// HostTable
///   HostTableHead > Row > For > <header widget>
///   HostTableBody > For > Row > For > <cell widget>
/// ```
///
/// `DataTable` accepts dynamically-created `List<DataColumn>` and
/// `List<DataRow>` values, so both `For` loops can remain dynamic. Unsupported
/// shapes retain the visual Column fallback and, importantly, remain visible
/// to native-complete degradation analysis.
struct FlutterDataTableShape<'a> {
    header_cells: &'a LayoutNode,
    body_rows: &'a LayoutNode,
    body_cells: &'a LayoutNode,
}

fn flutter_data_table_shape(host_table: &LayoutNode) -> Option<FlutterDataTableShape<'_>> {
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

    Some(FlutterDataTableShape {
        header_cells,
        body_rows,
        body_cells,
    })
}

/// Returns whether a HostTable layout has the canonical dynamic structure that
/// this emitter lowers to Flutter's native DataTable family.
///
/// Package capability analysis uses the same predicate so strict-profile
/// reporting cannot drift away from the actual lowering.
pub fn host_table_has_native_semantics(host_table: &LayoutNode) -> bool {
    flutter_data_table_shape(host_table).is_some()
}

// =====================================================================
// Widget tree walker
// =====================================================================

thread_local! {
    /// Property names the real emitter asked for, keyed by the layout-node
    /// occurrence that was current when it asked. `None` means recording is
    /// off, which is the normal emit path.
    static STYLE_READS: RefCell<Option<HashMap<usize, HashSet<String>>>> =
        const { RefCell::new(None) };
    /// The node currently being lowered. Recursive emission temporarily
    /// replaces this and restores its parent through [`StyleNodeScope`].
    static CURRENT_STYLE_NODE: Cell<Option<usize>> = const { Cell::new(None) };
    /// Authored base properties for every rendered, styled node occurrence.
    /// An unused stylesheet part never enters this map and therefore is not
    /// blamed on the emitter.
    static STYLED_NODES: RefCell<Option<HashMap<usize, RecordedStyledNode>>> =
        const { RefCell::new(None) };
}

/// One rendered node's authored base style, captured during a recorded emit.
struct RecordedStyledNode {
    part: String,
    props: Vec<(String, String)>,
}

/// Arms style-read recording for one complete Flutter emit (#12022).
///
/// `Drop` disarms even if emission panics. Nesting is rejected in debug builds
/// because it would hand the outer caller an empty recording -- precisely the
/// silent zero this feature exists to remove.
struct StyleReadRecorder;

impl StyleReadRecorder {
    fn arm() -> Self {
        debug_assert!(
            STYLE_READS.with(|reads| reads.borrow().is_none()),
            "style-read recording is already armed; nesting would silently empty the outer recording",
        );
        STYLE_READS.with(|reads| *reads.borrow_mut() = Some(HashMap::new()));
        STYLED_NODES.with(|nodes| *nodes.borrow_mut() = Some(HashMap::new()));
        CURRENT_STYLE_NODE.with(|current| current.set(None));
        Self
    }

    fn take_reads(&self) -> HashMap<usize, HashSet<String>> {
        STYLE_READS
            .with(|reads| reads.borrow_mut().take())
            .unwrap_or_default()
    }

    fn take_nodes(&self) -> HashMap<usize, RecordedStyledNode> {
        STYLED_NODES
            .with(|nodes| nodes.borrow_mut().take())
            .unwrap_or_default()
    }
}

impl Drop for StyleReadRecorder {
    fn drop(&mut self) {
        STYLE_READS.with(|reads| *reads.borrow_mut() = None);
        STYLED_NODES.with(|nodes| *nodes.borrow_mut() = None);
        CURRENT_STYLE_NODE.with(|current| current.set(None));
    }
}

/// Associates every style read made during one recursive lowering call with
/// the exact layout-node occurrence being emitted.
struct StyleNodeScope {
    previous: Option<usize>,
    armed: bool,
}

impl StyleNodeScope {
    fn enter(node: &LayoutNode, part_styles: &HashMap<String, String>) -> Self {
        let armed = STYLE_READS.with(|reads| reads.borrow().is_some());
        if !armed {
            return Self {
                previous: None,
                armed: false,
            };
        }

        let id = node as *const LayoutNode as usize;
        let previous = CURRENT_STYLE_NODE.with(|current| current.replace(Some(id)));
        if let Some(part) = node.part_name.as_deref() {
            if let Some(raw) = part_styles.get(part) {
                let mut props: Vec<(String, String)> = parse_style_props(raw).into_iter().collect();
                props.sort();
                STYLED_NODES.with(|nodes| {
                    if let Some(nodes) = nodes.borrow_mut().as_mut() {
                        nodes.insert(
                            id,
                            RecordedStyledNode {
                                part: part.to_string(),
                                props,
                            },
                        );
                    }
                });
            }
        }
        Self {
            previous,
            armed: true,
        }
    }
}

impl Drop for StyleNodeScope {
    fn drop(&mut self) {
        if self.armed {
            CURRENT_STYLE_NODE.with(|current| current.set(self.previous));
        }
    }
}

/// Record that the lowering asked the current node about `name`.
///
/// The question is recorded even when the property is absent: asking proves
/// that this code path knows how to consume that property when authored.
fn record_style_read(name: &str) {
    let Some(node) = CURRENT_STYLE_NODE.with(Cell::get) else {
        return;
    };
    STYLE_READS.with(|reads| {
        if let Some(reads) = reads.borrow_mut().as_mut() {
            reads.entry(node).or_default().insert(name.to_string());
        }
    });
}

/// Record a sibling-aware style read against the child that owns it.
///
/// Parent walkers sometimes have to choose a wrapper before entering the
/// child's recursive lowering scope. Keying the read directly avoids blaming
/// the parent's part for a property consumed on its child.
fn record_child_style_read(node: &LayoutNode, name: &str) {
    let id = node as *const LayoutNode as usize;
    STYLE_READS.with(|reads| {
        if let Some(reads) = reads.borrow_mut().as_mut() {
            reads.entry(id).or_default().insert(name.to_string());
        }
    });
}

/// Read one style property through the recording seam.
fn style_prop<'a>(props: &'a HashMap<String, String>, name: &str) -> Option<&'a String> {
    record_style_read(name);
    props.get(name)
}

/// Test one style property through the same recording seam.
fn has_style_prop(props: &HashMap<String, String>, name: &str) -> bool {
    record_style_read(name);
    props.contains_key(name)
}

/// One authored style property the Flutter emitter never consumed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DroppedStyleProperty {
    pub part: String,
    pub name: String,
    pub value: String,
    pub reason: String,
}

/// Every authored base property that Flutter's real lowering drops (#12022).
///
/// This runs the emitter with read recording armed. It does not compare the
/// stylesheet against a parallel list of supported names: a newly added
/// lowering stops its property being reported the moment it reads through
/// [`style_prop`] or [`has_style_prop`].
///
/// A part reused by multiple nodes is reported when any occurrence fails to
/// consume the property. A stylesheet part unused by the layout is omitted.
pub fn dropped_style_properties(
    interface: &MosmodelComponent,
    layout: &LayoutDef,
    style: &StyleDef,
) -> Vec<DroppedStyleProperty> {
    let recorder = StyleReadRecorder::arm();
    let emitted = from_pipeline(interface, layout, style);
    let reads = recorder.take_reads();
    let nodes = recorder.take_nodes();
    drop(recorder);
    if emitted.is_err() {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for (id, node) in nodes {
        let asked = reads.get(&id);
        for (name, value) in node.props {
            if asked.is_some_and(|names| names.contains(&name)) {
                continue;
            }
            if !seen.insert((node.part.clone(), name.clone())) {
                continue;
            }
            out.push(DroppedStyleProperty {
                reason: flutter_drop_reason(&name).to_string(),
                part: node.part.clone(),
                name,
                value,
            });
        }
    }
    out.sort_by(|a, b| (&a.part, &a.name).cmp(&(&b.part, &b.name)));
    out
}

fn flutter_drop_reason(name: &str) -> &'static str {
    match name {
        "box-shadow" => {
            "Flutter does not lower CSS box-shadow directly; authored depth must use the Mosaic elevation token"
        }
        "flex-grow" | "flex-shrink" | "flex" => {
            "Flutter expresses flex on the parent-owned child wrapper, and this widget occurrence did not consume it"
        }
        "position" | "top" | "right" | "bottom" | "left" => {
            "Flutter positioning requires a Stack parent and a Positioned child wrapper, which this occurrence does not build"
        }
        _ => "the Flutter emitter has no lowering for this property on this widget occurrence",
    }
}

/// Lower a moslayout node + its children to a Dart widget expression.
/// Returns the source already indented to `indent` columns; the
/// caller decides whether to wrap the expression in a return or pass
/// it as a child.
/// Wrap the emitted widget in `Opacity(..)` when its part authors one (#14708).
///
/// Flutter has no opacity *property* -- it is a widget that wraps a subtree, so
/// unlike every other style this cannot be folded into `Container`'s arguments.
/// Folding it into the colours instead would fade only the background and leave
/// the children opaque, which is a different picture from the authored one.
///
/// This sits as a thin wrapper around the real emitter rather than at each
/// `return` inside it: that function has nine-plus exit points, and wrapping
/// them individually would have missed some silently. One wrapper covers every
/// path by construction.
fn emit_widget_tree(
    node: &LayoutNode,
    indent: usize,
    part_styles: &HashMap<String, String>,
    component: &str,
    emits: &[EmitDecl],
    ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    let _style_scope = StyleNodeScope::enter(node, part_styles);
    // An explicitly sized descendant container wins over inherited table data.
    // Keep this in the shared walk so Row/Column/Stack and Box agree.
    let container_size = if ctx.table_font_size.is_some()
        && matches!(
            node.tag.as_str(),
            "Box" | "Row" | "Column" | "Stack" | "HostTable"
        ) {
        authored_font_size(node, part_styles)
    } else {
        None
    };
    let container_family = if ctx.table_font_size.is_some()
        && matches!(node.tag.as_str(), "Box" | "Row" | "Column" | "Stack")
    {
        node.part_name
            .as_deref()
            .and_then(|part| part_styles.get(part))
            .and_then(|style| style_prop(&parse_style_props(style), "font-family").cloned())
    } else {
        None
    };
    let ctx = TableCtx {
        sheet_font_family: container_family.as_deref().or(ctx.sheet_font_family),
        table_font_size: container_size.as_deref().or(ctx.table_font_size),
        ..ctx
    };

    let mut out = emit_widget_tree_inner(node, indent, part_styles, component, emits, ctx)?;
    let pad = " ".repeat(indent);

    // Leaf widgets do not expose a common width argument, so preserve authored
    // fixed widths with one wrapper shared by the text, input, and button
    // paths. Container primitives already lower width themselves, and the
    // remaining leaf emitters either have geometry-specific sizing or need a
    // separate constraint-aware design. A 100% leaf under a bounded non-Row
    // parent can use an infinite-width SizedBox: Flutter resolves that request
    // to the finite constraint supplied by the parent. Direct Row children are
    // handled by `emit_paired_children`, where `Expanded` is both legal and
    // guaranteed to be emitted exactly once. Other percentages remain visible
    // in the degradation report.
    if matches!(
        node.tag.as_str(),
        "Text" | "HostInput" | "Input" | "HostButton"
    ) {
        if let Some(width) = part_fixed_width(node, part_styles) {
            let body = out.trim_end_matches('\n');
            out = format!(
                "{pad}SizedBox(\n{pad}  width: {width},\n{pad}  child: {},\n{pad})\n",
                body.trim_start()
            );
        } else if !ctx.direct_row_child
            && ctx.width_bounded
            && part_has_fill_width(node, part_styles)
        {
            record_style_read("width");
            let body = out.trim_end_matches('\n');
            out = format!(
                "{pad}SizedBox(\n{pad}  width: double.infinity,\n{pad}  child: {},\n{pad})\n",
                body.trim_start()
            );
        }
    }

    // A wrapping Row supplies every direct child with its own finite share of
    // the row. `FractionallySizedBox` is legal here (unlike `Expanded`, which
    // only works in Flex parents) and works through a `For` body because the
    // direct-wrap marker is threaded through the meta-primitive unchanged.
    if ctx.direct_wrap_child && ctx.width_bounded {
        if let Some(fraction) = part_percent_width_fraction(node, part_styles) {
            record_style_read("width");
            let body = out.trim_end_matches('\n');
            out = format!(
                "{pad}FractionallySizedBox(\n{pad}  widthFactor: {},\n{pad}  child: {},\n{pad})\n",
                dart_fraction(fraction),
                body.trim_start()
            );
        }
    }

    // A scroll view only scrolls when its viewport is bounded. Container
    // primitives consume `height` in their own lowering, but HostScroll has
    // no native height argument; wrap it in a SizedBox so authored fixed
    // heights survive and the child cannot grow to its full content height.
    if node.tag == "HostScroll" {
        if let Some(height) = part_fixed_height(node, part_styles) {
            let body = out.trim_end_matches('\n');
            out = format!(
                "{pad}SizedBox(\n{pad}  height: {height},\n{pad}  child: {},\n{pad})\n",
                body.trim_start()
            );
        }
    }

    // `max-width` (#14851). Flutter has no max-width argument -- the lowering
    // is `ConstrainedBox`, a widget that WRAPS. Applied innermost of the two
    // wrappers so an opacity fades the capped box rather than the other way
    // round, which is the same reasoning as `.alpha` coming first in the
    // Compose chain (#14708).
    //
    // The `width: double.infinity` is not decoration. A ceiling is not a
    // width: without a fill the child sizes to its CONTENT, where CSS gives a
    // block `max-width: 760px` the parent's width up to 760. Compose needed
    // exactly the same pairing (#14833), and there the order of the two
    // mattered -- here it cannot, because the constraint and the fill are on
    // different widgets rather than in one chain.
    if let Some(cap) = part_max_width(node, part_styles) {
        let body = out.trim_end_matches('\n');
        let mut wrapped = String::new();
        wrapped.push_str(&format!("{pad}ConstrainedBox(\n"));
        wrapped.push_str(&format!(
            "{pad}  constraints: const BoxConstraints(maxWidth: {cap}),\n"
        ));
        wrapped.push_str(&format!("{pad}  child: SizedBox(\n"));
        wrapped.push_str(&format!("{pad}    width: double.infinity,\n"));
        wrapped.push_str(&format!("{pad}    child: {},\n", body.trim_start()));
        wrapped.push_str(&format!("{pad}  ),\n{pad})\n"));
        out = wrapped;
    }

    if let Some(expr) = part_opacity_expr(node, part_styles) {
        let body = out.trim_end_matches('\n');
        out = format!(
            "{pad}Opacity(\n{pad}  opacity: {expr},\n{pad}  child: {},\n{pad})\n",
            body.trim_start()
        );
    }
    Ok(out)
}

/// The authored `max-width` for a part, in logical pixels (#14851).
///
/// Seven of the eight backends lower this; Flutter was the last that did not,
/// measured on a minimal probe rather than assumed. Engram authors it on all
/// seven of its screens and Trestle on its task list, so a Flutter build of
/// either renders those as full-width sprawl.
///
/// Base only, no state layers: nothing authors a per-state `max-width`, and a
/// cap that changes on hover would want an animation story this does not have.
fn part_max_width(node: &LayoutNode, part_styles: &HashMap<String, String>) -> Option<String> {
    let part = node.part_name.as_deref()?;
    let props = part_styles.get(part)?;
    let parsed = parse_style_props(props);
    let raw = style_prop(&parsed, "max-width")?.clone();
    let trimmed = raw.trim().trim_end_matches("px").trim();
    // Emit the PARSED value, not the authored text. This validated one
    // thing and emitted another -- the classic shape where a guard proves
    // nothing about what ships. `+760px` parses as a finite positive f64
    // (Rust's float grammar accepts a leading `+`) and was emitted
    // verbatim as `maxWidth: +760`, which Dart has no unary `+` for: a
    // hard compile error from one authored value. A 22-digit literal got
    // through the same way and Dart rejects it as
    // `integer_literal_imprecise_as_double`.
    //
    // Formatting the parse closes both, and matches every other length
    // path in this file.
    const MAX_EXACT_INT: f64 = 9_007_199_254_740_992.0; // 2^53
    let value = trimmed
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v > 0.0 && v.abs() <= MAX_EXACT_INT)?;
    Some(format!("{value}"))
}

fn part_fixed_height(node: &LayoutNode, part_styles: &HashMap<String, String>) -> Option<String> {
    let part = node.part_name.as_deref()?;
    let props = part_styles.get(part)?;
    let parsed = parse_style_props(props);
    style_prop(&parsed, "height").and_then(|value| fixed_pixel_length(value))
}

/// The authored fixed pixel width for a part, recording support only after the
/// value is proven representable as a finite non-negative Dart length.
fn part_fixed_width(node: &LayoutNode, part_styles: &HashMap<String, String>) -> Option<String> {
    let part = node.part_name.as_deref()?;
    let props = part_styles.get(part)?;
    let parsed = parse_style_props(props);
    let width = parsed
        .get("width")
        .and_then(|value| fixed_pixel_length(value))?;
    record_style_read("width");
    Some(width)
}

/// Whether a part asks to fill exactly 100% of its parent's width.
///
/// This deliberately recognizes no other percentage. Callers must first prove
/// that their Flutter layout context supplies a finite horizontal constraint,
/// and must record the style read only after choosing a concrete lowering.
fn part_has_fill_width(node: &LayoutNode, part_styles: &HashMap<String, String>) -> bool {
    part_percent_width_fraction(node, part_styles) == Some(1.0)
}

/// A part's authored percentage width as a parent-relative fraction.
///
/// Values must be finite and in `(0, 100]`. Parsing before formatting keeps
/// authored text out of generated Dart, and the lower bound is the smallest
/// value that still rounds to a non-zero integer flex weight.
fn part_percent_width_fraction(
    node: &LayoutNode,
    part_styles: &HashMap<String, String>,
) -> Option<f64> {
    let part = node.part_name.as_deref()?;
    let props = part_styles.get(part)?;
    let parsed = parse_style_props(props);
    let raw = parsed.get("width")?.trim().trim_matches('"').trim();
    let percent = raw.strip_suffix('%')?.trim().parse::<f64>().ok()?;
    (percent.is_finite() && (0.0001..=100.0).contains(&percent)).then_some(percent / 100.0)
}

/// Print a parsed fraction for Dart to six decimal places without trailing
/// zeroes. This matches the precision already used by the Compose backend.
fn dart_fraction(fraction: f64) -> String {
    ((fraction * 1_000_000.0).round() / 1_000_000.0).to_string()
}

fn fraction_flex(fraction: f64) -> u32 {
    (fraction * 1_000_000.0).round().max(1.0) as u32
}

/// The `opacity:` argument for a part, or `None` when none is authored.
///
/// State-layered opacity is the shape that matters -- `state disabled {
/// opacity : $opacity-disabled ; }` is what UI57's disabled treatment is built
/// on -- so the layers are folded into a conditional expression, base value
/// last as the fallback.
fn part_opacity_expr(node: &LayoutNode, part_styles: &HashMap<String, String>) -> Option<String> {
    let part = node.part_name.as_deref()?;
    let base = part_styles.get(part).and_then(|props| {
        let parsed = parse_style_props(props);
        style_prop(&parsed, "opacity").cloned()
    });
    let layers: Vec<(String, String)> = collect_cell_state_layers(node, part, part_styles)
        .into_iter()
        .filter_map(|layer| layer.opacity.clone().map(|value| (layer.cond, value)))
        .collect();
    if base.is_none() && layers.is_empty() {
        return None;
    }
    let mut expr = dart_opacity_literal(&base.unwrap_or_else(|| "1".to_string()));
    for (cond, value) in layers.into_iter().rev() {
        let value = dart_opacity_literal(&value);
        expr = format!("({cond}) ? {value} : {expr}");
    }
    Some(expr)
}

/// Render one authored opacity value as a Dart **double** literal.
///
/// `Opacity(opacity: ...)` is typed `double`. Dart accepts a bare integer
/// LITERAL there -- `cond ? 0.4 : 1` analyzes clean, because an int literal in
/// a double context is converted at compile time -- so the explicit `.0` is
/// normalization rather than a fix: it matches how the rest of this emitter
/// renders numbers (`dart_double_literal`) and keeps both arms of the
/// conditional reading as the same type. What Dart does NOT accept is a
/// `num`-typed expression, which is why the conversion happens per ARM and not
/// once around the whole expression. A value that is not a finite number (an
/// authored expression, say) is passed through untouched.
fn dart_opacity_literal(value: &str) -> String {
    let trimmed = value.trim();
    match trimmed.parse::<f64>() {
        Ok(number) if number.is_finite() => dart_double_literal(number),
        // SECURITY -- this arm used to be `trimmed.to_string()`, passing
        // authored text verbatim into `Opacity(opacity: {expr}, ..)`.
        // Exactly the hole just closed in `css_color_to_dart`, on a
        // different helper and reachable the same way: a quoted STRING
        // style value is unquoted before it arrives, so
        // `opacity: "1 ), child: evil(/*"` emitted
        //
        //     Opacity(opacity: 1 ), child: evil(/*, child: ..)
        //
        // escaping the argument and commenting out what followed.
        //
        // A non-numeric opacity now falls back to fully opaque rather
        // than being emitted. Dropping the declaration is the same
        // choice the colour path makes, and an authored value the
        // emitter cannot understand should not become code.
        _ => "1.0".to_string(),
    }
}

fn emit_widget_tree_inner(
    node: &LayoutNode,
    indent: usize,
    part_styles: &HashMap<String, String>,
    component: &str,
    emits: &[EmitDecl],
    ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);

    // --- Routing: kernel primitives with custom lowerings ---
    if node.tag == "HostSurface" {
        return emit_host_surface(node, indent);
    }
    // `Input` is the pre-UI29 spelling of `HostInput`, retained for
    // capabilities such as multiline editing that the first HostInput
    // contract did not carry. Every other emitter of the eight accepts both
    // (#14861); Flutter accepted only `HostInput`, so a bare `Input` fell
    // through to the unresolved-component fallback and became
    // `SizedBox.shrink()` -- an empty widget where a text field belongs.
    //
    // That reached a shipped product: `mosaic-pkg-notes` authors
    // `Input [ notes-body-input ]`, TaskApp embeds Notes, and TaskApp's
    // Flutter build had no notes input at all while reporting ZERO
    // degradations.
    if node.tag == "HostInput" || node.tag == "Input" {
        return emit_host_input(node, indent, part_styles, component, emits, ctx);
    }
    if node.tag == "HostButton" {
        return emit_host_button(node, indent, part_styles, component, emits, ctx);
    }
    if node.tag == "HostCheckbox" {
        return emit_host_checkbox(node, indent, part_styles, component, emits, ctx);
    }
    if node.tag == "HostRadio" {
        return emit_host_radio(node, indent, part_styles, component, emits, ctx);
    }
    if node.tag == "HostSlider" {
        return emit_host_slider(node, indent, component, emits);
    }
    if node.tag == "HostProgressRing" {
        return emit_host_progress_ring(node, indent, part_styles);
    }
    if node.tag == "HostScroll" {
        return emit_host_scroll(node, indent, part_styles, component, emits, ctx);
    }
    if node.tag == "HostNavigationSplit" {
        return emit_host_navigation_split(node, indent, part_styles, component, emits, ctx);
    }
    if node.tag == "HostDialog" {
        return emit_host_dialog(node, indent, part_styles, component, emits, ctx);
    }
    if node.tag == "HostTable" {
        return emit_host_table(node, indent, part_styles, component, emits, ctx);
    }
    if node.tag == "HostDraggable" {
        return emit_host_draggable(node, indent, part_styles, component, emits, ctx);
    }
    if node.tag == "HostDropTarget" {
        return emit_host_drop_target(node, indent, part_styles, component, emits, ctx);
    }
    // UI29-4 kernel — three new primitives. `HostLink` lowers to an
    // `InkWell` wrapping a `Text` (with a `url_launcher` TODO comment
    // since Flutter has no built-in URL-launch capability without an
    // external package), `HostTooltip` to Flutter's first-class
    // `Tooltip(message:, child:)` widget, and `HostNumberInput` to a
    // `TextField` configured with `TextInputType.number` so mobile
    // devices show the numeric keypad.
    if node.tag == "HostLink" {
        return emit_host_link(node, indent, component, emits, ctx);
    }
    if node.tag == "HostTooltip" {
        return emit_host_tooltip(node, indent, part_styles, component, emits, ctx);
    }
    if node.tag == "HostNumberInput" {
        return emit_host_number_input(node, indent, component);
    }
    if node.tag == "Text" {
        return emit_text(node, indent, part_styles, ctx);
    }
    if node.tag == "Image" {
        return Ok(emit_image(node, indent));
    }
    if node.tag == "Spacer" {
        return Ok(format!("{pad}const SizedBox(width: 8, height: 8)\n"));
    }
    if node.tag == "Divider" {
        return Ok(format!("{pad}const Divider()\n"));
    }
    if node.tag == "Path" {
        return emit_path(node, indent, part_styles, ctx.direct_stack_child);
    }
    if node.tag == "Icon" {
        // X5 (Flutter analog): semantic-glyph lowering before the
        // default `Icon(Icons.<source>)` path.  When the glyph is a
        // *semantic* name (currently only `"spinner"`), emit the
        // Material widget that natively expresses that semantic —
        // `CircularProgressIndicator()` for `"spinner"`.  Without
        // this, the toolkit's `Icon (glyph: "spinner")` would render
        // as a static star (the `unwrap_or("star")` default, because
        // the Flutter emitter looks for `source` not `glyph` —
        // see the prop-name compatibility note below).
        //
        // The semantic table mirrors mosaic-emit-xaml's X5 fix.  Each
        // backend ships its own native-widget map for the same
        // semantic names so the kernel layout stays backend-agnostic.
        let semantic_name =
            find_string_prop(node, "glyph").or_else(|| find_string_prop(node, "source"));
        if let Some(name) = semantic_name {
            if let Some(widget) = semantic_glyph_flutter_widget(name) {
                return Ok(format!("{pad}{widget}\n"));
            }
        }
        // Default to a placeholder symbol if no `source` keyword is
        // supplied. Authors can override via the source prop pointing
        // at a `Icons.<name>` identifier (we pass it through verbatim,
        // assuming the host imports `material.dart` which provides
        // the `Icons` constants).  For prop-name compatibility we
        // also accept `glyph` (the toolkit's preferred name) — keeps
        // the same .mll source working on both XAML and Flutter
        // without duplicating Icon declarations.
        let source = find_string_prop(node, "source")
            .or_else(|| find_string_prop(node, "glyph"))
            .unwrap_or("star");
        let safe = sanitize_dart_identifier(source);
        return Ok(format!("{pad}Icon(Icons.{safe})\n"));
    }

    // --- Routing: container primitives with generic flexbox-style children walks ---
    let container = match node.tag.as_str() {
        "Box" => Some("Container"),
        "Row" => Some("Row"),
        "Column" => Some("Column"),
        "Stack" => Some("Stack"),
        // UI28-1 / U29-D1 — HostTable structural sub-tags lower to
        // `Column` containers on Flutter (Flutter has no semantic
        // `<thead>`/`<tbody>`/`<colgroup>` equivalent — DataTable
        // requires up-front DataColumn/DataRow lists that don't fit
        // the For-driven dynamic shape). The visual nesting matches:
        // HostTableHead becomes a `Column` containing the header
        // Row; HostTableBody becomes a `Column` containing data
        // Rows; HostTableFoot the same. Accessibility for the table
        // semantics is the host's responsibility on Flutter today.
        "HostTableHead" | "HostTableBody" | "HostTableFoot" | "HostTableColGroup" => Some("Column"),
        _ => None,
    };
    // `Col` is a sub-tag of HostTableColGroup with no visual
    // contribution on Flutter (Flutter columns don't have a
    // pre-allocated `<col>` analog — column widths come from cell
    // intrinsic sizing or explicit SizedBox wrappers around cells).
    // Emit a zero-height SizedBox so the parent Column doesn't get
    // an empty slot that breaks rendering.
    if node.tag == "Col" {
        let pad = " ".repeat(indent);
        return Ok(format!(
            "{pad}const SizedBox.shrink() /* Col — Flutter colgroup has no visual analog */\n"
        ));
    }
    if let Some(widget) = container {
        return emit_container(node, widget, indent, part_styles, component, emits, ctx);
    }

    // --- Routing: meta-primitives ---
    //
    // `For` / `If` / `Else` are control-flow primitives (UI29 §3.1
    // and §3.2). They lower to Dart control-flow expressions wrapped
    // in a self-contained widget so they slot into any parent that
    // expects a single child:
    //
    //   - `For`        → `Column(children: <coll>.map(...).toList())`
    //   - `If`         → `(<cond>) ? <then> : const SizedBox.shrink()`
    //   - `If`+`Else`  → `(<cond>) ? <then> : <else>` — but the
    //     pairing happens at the parent (see `emit_paired_children`)
    //     because we need the next sibling to combine them.
    //
    // A bare `Else` here means the moslayout analyzer let through an
    // orphan (the validator should reject this, but the emitter is
    // defensive). Emit a comment widget so the file still compiles.
    //
    // The standalone routes here cover the case where `For`/`If`
    // appear as the SINGLE child of a parent (`child: For(...)`) —
    // i.e. when the parent's emitter calls `emit_widget_tree` directly
    // on the meta-primitive instead of routing through
    // `emit_paired_children`. The container walker
    // (`emit_container_paired_children`) handles the multi-child case
    // where `If`/`Else` siblings need to combine.
    match node.tag.as_str() {
        // Standalone `For` — NOT a direct child of a Row/Column
        // children-list (the spread path in `emit_paired_children`
        // handles that case). Falls back to a self-contained
        // `Column(children: …map().toList())` so it slots into any
        // single-child parent.
        "For" => return emit_for_dart(node, indent, part_styles, component, emits, ctx),
        // Standalone If — no Else paired. The container walker fuses
        // sibling pairs, so this branch fires only when If is the lone
        // child or the parent didn't pair-walk.
        "If" => return emit_if_dart(node, None, indent, part_styles, component, emits, ctx),
        "Else" => {
            return Ok(format!(
                "{pad}/* orphan Else — analyzer should have rejected this */ const SizedBox.shrink()\n"
            ));
        }
        _ => {}
    }

    // --- Unresolved component reference ---
    //
    // This used to emit `/* TODO: component reference 'X' not yet resolved */
    // const SizedBox.shrink()` and return Ok, on the reasoning that the
    // package-resolver wiring was a follow-up and a labelled placeholder let
    // the file type-check meanwhile. That follow-up landed: UI34's resolver
    // inlines every `pkg::P::C` node before emit and leaves backends a tree
    // with no qualified tags.
    //
    // The placeholder outlived its reason and became a way to ship a hole.
    // `from_pipeline` returning Ok meant every gate downstream passed while
    // the component was simply absent, occupying zero pixels -- which is how
    // `mosaic-pkg-grid` looked supported on Flutter while six backends
    // refused it (#14867). Flutter was not the one that supported the
    // package; it was the one that could not report the failure (#14892).
    //
    // Falling through to `UnknownPrimitive` puts this backend on the same
    // footing as the other seven, all of which were measured rejecting the
    // same input.

    Err(PipelineEmitError::UnknownPrimitive(node.tag.clone()))
}

/// Walk a container primitive (`Box`/`Row`/`Column`/`Stack`) into a
/// Flutter widget with a `children: [...]` list. Box maps to
/// `Container` with an optional inner `child` (single-child) or
/// `Column` (multi-child); the other three map directly to the
/// matching Flutter widget.
fn emit_container(
    node: &LayoutNode,
    widget: &str,
    indent: usize,
    part_styles: &HashMap<String, String>,
    component: &str,
    emits: &[EmitDecl],
    ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let inner_pad = " ".repeat(indent + 2);

    let style_props = node
        .part_name
        .as_deref()
        .and_then(|p| part_styles.get(p).map(String::as_str))
        .unwrap_or("");
    let props = parse_style_props(style_props);
    let wraps = widget == "Row"
        && style_prop(&props, "flex-wrap")
            .is_some_and(|value| value.trim().trim_matches('"') == "wrap");
    if wraps {
        record_style_read("flex-wrap");
    }
    let emitted_widget = if wraps { "Wrap" } else { widget };
    let state_layers = node
        .part_name
        .as_deref()
        .map(|part| collect_cell_state_layers(node, part, part_styles))
        .unwrap_or_default();
    let width = style_prop(&props, "width").and_then(|v| fixed_pixel_length(v));
    let height = style_prop(&props, "height").and_then(|v| fixed_pixel_length(v));
    let elevation = elevation_tier(&props);
    // Is THIS container's own width bounded? A non-flex child of a `Row` is
    // measured with an unbounded max width, and that unboundedness passes
    // down through any intermediate container -- a `Column` inside such a
    // `Row` is unbounded too, and so is a `Row` inside that `Column`.
    //
    // The previous form asked only `!ctx.direct_row_child`, i.e. "my parent
    // is not a Row", and so treated one level of indirection as bounded.
    // Trestle's `Row [subline]` sits at `Row [topbar] > Column [title-block] >
    // Row [subline]` and was judged flex-accepting while measuring unbounded;
    // putting a flexible child in it throws
    // `RenderFlex children have non-zero flex but incoming width constraints
    // are unbounded` (#14857).
    // A `max-width` cap is a bound this emitter is about to write into the
    // output itself -- the `ConstrainedBox` goes on a few lines below,
    // unconditionally -- so it is a SOURCE of boundedness, not an inherited
    // flag, and it survives the direct-Row-child reset on the last line.
    //
    // That distinction is the whole fix (#14902). Threading `width_bounded`
    // down from the cap instead was inert (#14901): a capped node is itself
    // usually a direct Row child, so the reset discarded the flag the moment
    // it arrived.
    let width_bounded = width.is_some()
        || part_max_width(node, part_styles).is_some()
        || part_flex_grow(node, part_styles).is_some()
        || (!ctx.direct_row_child && ctx.width_bounded);
    let row_accepts_flex = widget == "Row" && !wraps && width_bounded;
    let height_bounded = height.is_some()
        || (ctx.direct_column_child
            && ctx.direct_column_accepts_flex
            && part_flex_grow(node, part_styles).is_some())
        || (!ctx.direct_column_child && ctx.height_bounded);
    let column_accepts_flex = widget == "Column" && height_bounded;
    let child_ctx = TableCtx {
        direct_row_child: widget == "Row" && !wraps,
        direct_row_accepts_flex: row_accepts_flex,
        direct_wrap_child: wraps && width_bounded,
        direct_column_child: widget == "Column",
        direct_column_accepts_flex: column_accepts_flex,
        direct_stack_child: widget == "Stack",
        width_bounded,
        height_bounded,
        ..ctx
    };

    // Special case for Box → Container.
    if widget == "Container" {
        // Drag/drop bodies are vertical lists. Reading `gap` even for a
        // literal single child correctly treats it as a supported no-op. A
        // single authored `For`, however, evaluates to many children and must
        // flow through the list path below so spacing is inserted after the
        // loop is evaluated.
        let drag_gap = matches!(node.tag.as_str(), "HostDraggable" | "HostDropTarget")
            .then(|| style_prop(&props, "gap"))
            .flatten()
            .map(|value| parse_pixel_value(value));
        let expands_to_child_list = node.children.len() == 1 && node.children[0].tag == "For";
        // Styled-cell path (Bug B). A Box that carries a `part_name`
        // with real styling — a border, background, height, text-align,
        // and/or `state-when-*` highlights — must lower to a `Container`
        // whose visual properties live in a `BoxDecoration` (a Container
        // can't take BOTH `color:` and `decoration:`; the background goes
        // INSIDE the decoration when a border is also present). The cell
        // also threads the column width (`columnWidths[<idx>]`) and folds
        // its `state-when-selected` / `state-when-editing` predicates into
        // conditional background + text colour. See `emit_styled_box`.
        if let Some(part) = node.part_name.as_deref() {
            if part_has_decoration(style_props)
                || node_has_state_when(node)
                || part_has_slot_state(part, part_styles)
            {
                return emit_styled_box(
                    node,
                    part,
                    indent,
                    part_styles,
                    component,
                    emits,
                    child_ctx,
                );
            }
        }

        // Plain Box (no decorative styling) — keep the lightweight inline
        // form. A `Container` with no children just collapses to the box;
        // multiple children need a child Column wrapper since Container
        // only accepts one direct child.
        let style_args = style_to_container_args(style_props);
        if node.children.len() == 1
            && style_args.is_empty()
            && !(drag_gap.is_some() && expands_to_child_list)
        {
            // If the resolved Mosaic style has no Flutter-visible container
            // properties, this wrapper changes neither layout nor visuals.
            return emit_widget_tree(
                &node.children[0],
                indent,
                part_styles,
                component,
                emits,
                child_ctx,
            );
        }
        if node.children.is_empty() {
            return Ok(format!(
                "{pad}Container({})\n",
                style_to_container_args(style_props)
            ));
        }
        if node.children.len() == 1 && !(drag_gap.is_some() && expands_to_child_list) {
            let child_src = emit_widget_tree(
                &node.children[0],
                indent + 2,
                part_styles,
                component,
                emits,
                child_ctx,
            )?;
            let child_src = child_src.trim_end_matches('\n');
            let style_prefix = if style_args.is_empty() {
                String::new()
            } else {
                format!("{inner_pad}{style_args},\n")
            };
            return Ok(format!(
                "{pad}Container(\n{style_prefix}{inner_pad}child: {child_src}\n{pad})\n",
            ));
        }
        let children = emit_paired_children(
            &node.children,
            indent + 4,
            part_styles,
            component,
            emits,
            child_ctx,
        )?;
        let style_prefix = if style_args.is_empty() {
            String::new()
        } else {
            format!("{inner_pad}{style_args},\n")
        };
        let child = if matches!(node.tag.as_str(), "HostDraggable" | "HostDropTarget") {
            if let Some(gap) = drag_gap {
                format!(
                    "Column(children: _mosaicWithGap(<Widget>[\n{children}{pad}  ], {gap}, Axis.vertical))"
                )
            } else {
                format!("Column(children: [\n{children}{pad}  ])")
            }
        } else {
            format!("Column(children: [\n{children}{pad}  ])")
        };
        return Ok(format!(
            "{pad}Container(\n{style_prefix}{pad}  child: {child}\n{pad})\n"
        ));
    }

    // Row / Column / Stack — direct Flutter widgets with a children list.
    // `emit_paired_children` handles the For-spread (Bug A): a `For`
    // child of this Row/Column SPREADS its mapped widgets into THIS
    // `children: [...]` list, so the Row lays cells across and the
    // Column stacks rows down — the parent controls orientation.
    let children = emit_paired_children(
        &node.children,
        indent + 4,
        part_styles,
        component,
        emits,
        child_ctx,
    )?;

    let gap = if matches!(widget, "Row" | "Column") {
        style_prop(&props, "gap").map(|value| parse_pixel_value(value))
    } else {
        None
    };
    let cross_axis_alignment = (!wraps)
        .then(|| flutter_cross_axis_alignment(&props, widget))
        .flatten();
    let cross_axis_arg = cross_axis_alignment
        .map(|alignment| format!("{inner_pad}crossAxisAlignment: {alignment},\n"))
        .unwrap_or_default();
    let body = if children.is_empty() {
        if wraps && gap.is_some() {
            let gap = gap.as_deref().expect("checked above");
            format!(
                "{pad}const {emitted_widget}(spacing: {gap}, runSpacing: {gap}, children: [])\n"
            )
        } else if let Some(alignment) = cross_axis_alignment {
            format!("{pad}const {emitted_widget}(crossAxisAlignment: {alignment}, children: [])\n")
        } else {
            format!("{pad}const {emitted_widget}(children: [])\n")
        }
    } else if wraps {
        let gap_args = gap
            .as_deref()
            .map(|gap| format!("{inner_pad}spacing: {gap},\n{inner_pad}runSpacing: {gap},\n"))
            .unwrap_or_default();
        format!(
            "{pad}{emitted_widget}(\n{gap_args}{inner_pad}children: [\n{children}{inner_pad}],\n{pad})\n"
        )
    } else if let Some(gap) = gap.as_deref() {
        let axis = if widget == "Row" {
            "Axis.horizontal"
        } else {
            "Axis.vertical"
        };
        format!(
            "{pad}{emitted_widget}(\n{cross_axis_arg}{inner_pad}children: _mosaicWithGap(<Widget>[\n{children}{inner_pad}], {gap}, {axis}),\n{pad})\n"
        )
    } else {
        format!("{pad}{emitted_widget}(\n{cross_axis_arg}{inner_pad}children: [\n{children}{inner_pad}],\n{pad})\n")
    };

    // `Row`/`Column`/`Stack` have no decoration mechanism of their own
    // (unlike `Box` → `Container`), so a part declaring `width`/`height`
    // and/or `elevation` (UI41, #12028 item 1) gets wrapped in a
    // `Container` carrying those properties directly.
    //
    // `width`/`height` matter beyond visual sizing: a real crash
    // (mosaic-emit-flutter issue #13429) traced to exactly this gap — a
    // `Row`/`Column` with an explicit `width:` (e.g. the app-shell `rail`,
    // `width: 236px`) that never reached the generated Dart rendered with
    // NO size at all. A `Row`'s non-flex children get UNBOUNDED width by
    // design (so they can shrink-wrap to their own content), and an
    // unsized `Column` propagates that same unboundedness straight down
    // to its own descendants — so any `Expanded` anywhere inside that
    // subtree (a `Row(children: [Expanded(TextField), Button])`, a very
    // common real shape) crashes with "RenderFlex children have non-zero
    // flex but incoming width constraints are unbounded." Applying the
    // part's own `width`/`height` via this wrapper gives the subtree a
    // real, bounded size again, matching what `Box`'s decoration path
    // already does for the same properties.
    let base_background = style_prop(&props, "background")
        .or_else(|| style_prop(&props, "background-color"))
        .and_then(|value| css_color_to_dart(value));
    let base_foreground = style_prop(&props, "color").and_then(|value| css_color_to_dart(value));
    let base_font_size = props
        .get("font-size")
        .and_then(|value| strict_pixel_length(value))
        .inspect(|_| record_style_read("font-size"));
    let base_font_weight = flutter_font_weight(&props);
    let base_padding = style_prop(&props, "padding").map(|value| parse_pixel_value(value));
    let has_background =
        base_background.is_some() || state_layers.iter().any(|layer| layer.background.is_some());
    let has_foreground =
        base_foreground.is_some() || state_layers.iter().any(|layer| layer.text_color.is_some());
    let has_typography = has_foreground || base_font_size.is_some() || base_font_weight.is_some();
    let has_border = flutter_has_border(&props, &state_layers);
    let has_border_radius = flutter_border_radius(&props).is_some();
    // Asks about the SHORTHAND, the longhands and the state layers. It used
    // to ask only about the shorthand, so a part authoring nothing but
    // `padding-top`/`-left`/... was skipped here entirely and rendered with
    // no padding at all -- not collapsed, absent (#15249).
    let has_padding = base_padding.is_some()
        || flutter_padding_edges(&props).is_some()
        || state_layers.iter().any(|layer| layer.padding.is_some());

    if width.is_some()
        || height.is_some()
        || elevation.is_some()
        || has_background
        || has_typography
        || has_border
        || has_border_radius
        || has_padding
    {
        // `SizedBox` when there's only sizing to carry (no `decoration:`
        // to attach) — `flutter analyze`'s `sized_box_for_whitespace`
        // lint prefers it over a `Container` that does nothing but size
        // its child, and it's the more idiomatic Flutter shape anyway.
        let wrapper = if elevation.is_none()
            && !has_background
            && !has_typography
            && !has_border
            && !has_border_radius
            && !has_padding
        {
            "SizedBox"
        } else {
            "Container"
        };
        let mut wrapper_args: Vec<String> = Vec::new();
        if let Some(w) = &width {
            wrapper_args.push(format!("width: {w}"));
        }
        if let Some(h) = &height {
            wrapper_args.push(format!("height: {h}"));
        }
        if has_padding {
            // A state layer that overrides padding still resolves to ONE
            // value, and that path is unchanged: 12 of the 1178 authored
            // padding declarations in the repo sit inside a state block, and
            // none of them needs per-edge resolution. Everything else --
            // the other 99% -- now resolves edge by edge (#15249).
            let layered = state_layers.iter().any(|layer| layer.padding.is_some());
            let arg = match flutter_padding_edges(&props) {
                Some(edges) if !layered => flutter_edge_insets(&edges, false),
                _ => {
                    let padding = state_color_expr(
                        &state_layers,
                        |layer| layer.padding.as_ref(),
                        base_padding.as_deref().unwrap_or("0"),
                    );
                    format!("EdgeInsets.all({padding})")
                }
            };
            wrapper_args.push(format!("padding: {arg}"));
        }
        if has_background || has_border || has_border_radius || elevation.is_some() {
            let background = has_background.then(|| {
                state_color_expr(
                    &state_layers,
                    |layer| layer.background.as_ref(),
                    base_background.as_deref().unwrap_or("Colors.transparent"),
                )
            });
            let decoration = flutter_decoration_parts(&props, &state_layers, background, elevation);
            wrapper_args.push(format!(
                "decoration: BoxDecoration({})",
                decoration.join(", ")
            ));
        }
        let args_str: String = wrapper_args
            .iter()
            .map(|a| format!("{inner_pad}{a},\n"))
            .collect();
        let body_trimmed = body.trim_start().trim_end_matches('\n');
        let child = if has_typography {
            let mut text_style_parts = Vec::new();
            if has_foreground {
                let foreground = state_color_expr(
                    &state_layers,
                    |layer| layer.text_color.as_ref(),
                    base_foreground.as_deref().unwrap_or("null"),
                );
                text_style_parts.push(format!("color: {foreground}"));
            }
            if let Some(size) = base_font_size {
                text_style_parts.push(format!("fontSize: {size}"));
            }
            if let Some(weight) = base_font_weight {
                text_style_parts.push(format!("fontWeight: {weight}"));
            }
            format!(
                "DefaultTextStyle.merge(style: TextStyle({}), child: {body_trimmed})",
                text_style_parts.join(", ")
            )
        } else {
            body_trimmed.to_string()
        };
        let wrapped = format!("{pad}{wrapper}(\n{args_str}{inner_pad}child: {child}\n{pad})\n");
        if per_edge_border_expr(&props).is_some() {
            if let Some(radius) = flutter_border_radius(&props) {
                record_style_read("border-radius");
                let body = wrapped.trim_end_matches('\n');
                return Ok(format!(
                    "{pad}ClipRRect(\n{inner_pad}borderRadius: BorderRadius.circular({radius}),\n{inner_pad}child: {},\n{pad})\n",
                    body.trim_start()
                ));
            }
        }
        return Ok(wrapped);
    }
    Ok(body)
}

fn flutter_cross_axis_alignment(
    props: &HashMap<String, String>,
    widget: &str,
) -> Option<&'static str> {
    let value = props.get("align")?.trim();
    let alignment = match (widget, value) {
        ("Row", "center-vertical" | "center")
        | ("Column", "center-horizontal" | "center") => "CrossAxisAlignment.center",
        _ => return None,
    };
    record_style_read("align");
    Some(alignment)
}

/// Walk a sibling list with two pieces of sibling-aware behaviour:
///
/// 1. An `If` followed immediately by `Else` is consumed as a pair
///    and lowered via [`emit_if_dart`] with the Else branch wired
///    in. The Else is skipped on the next loop step.
/// 2. Everything else delegates to [`emit_widget_tree`].
///
/// Returns the comma-joined widget list ready to splice into a
/// `children: [...]` argument. Each emitted child has the trailing
/// comma and newline appended by this function — the caller does
/// **not** add them again.
///
/// Mirrors `emit_children` in the SwiftUI backend; the routing logic
/// is identical because both languages model `If`/`Else` as
/// expression-form conditionals returning a view.
fn emit_paired_children(
    children: &[LayoutNode],
    indent: usize,
    part_styles: &HashMap<String, String>,
    component: &str,
    emits: &[EmitDecl],
    ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    let mut out = String::new();
    let mut i = 0;
    while i < children.len() {
        let child = &children[i];
        if child.tag == "If" {
            // Peek for `Else` immediately after; pair if present.
            let else_node = children.get(i + 1).filter(|n| n.tag == "Else");
            let if_src =
                emit_if_dart(child, else_node, indent, part_styles, component, emits, ctx)?;
            let trimmed = if_src.trim_end_matches('\n');
            out.push_str(trimmed);
            out.push_str(",\n");
            i += if else_node.is_some() { 2 } else { 1 };
            continue;
        }
        // Bug A — a `For` that is a DIRECT child of this container's
        // children-list SPREADS its mapped widgets into the parent's
        // `children: [ ... ]` using Dart's collection-spread (`...expr`),
        // instead of nesting a standalone `Column`. The parent (a Row vs
        // a Column) then controls orientation: header `Row` + cell `Row`
        // lay their `For`-mapped cells ACROSS; the outer body `Column`
        // stacks `For`-mapped rows DOWN. Nesting a `Column` here was the
        // bug that made the header A–E and each row's cells render as a
        // vertical stack.
        if child.tag == "For" {
            let spread = emit_for_spread(child, indent, part_styles, component, emits, ctx)?;
            out.push_str(spread.trim_end_matches('\n'));
            out.push_str(",\n");
            i += 1;
            continue;
        }
        // Orphan Else falls through to the standalone routing in
        // `emit_widget_tree`, which emits a documenting placeholder.
        // #15213 -- gated on `direct_row_accepts_flex` as well, which is
        // what the comment further down already claims of `Expanded` and
        // what was never true of it. An `Expanded` under a Row that is
        // measured with an unbounded max width throws
        // `RenderFlex children have non-zero flex but incoming width
        // constraints are unbounded`, taking out the widget and its
        // ancestry.
        //
        // Declining a relative width (the rest of this change) removes the
        // `SizedBox` that used to be such a subtree's only bound, so
        // without this the fix would convert a silently-blank subtree into
        // a thrown layout error -- a different failure, not a fixed one.
        let flex = ((ctx.direct_row_child && ctx.direct_row_accepts_flex)
            || (ctx.direct_column_child && ctx.direct_column_accepts_flex))
            .then(|| part_flex_grow(child, part_styles))
            .flatten();
        let percent_width = ctx.direct_row_child
            && ctx.direct_row_accepts_flex
            && part_percent_width_fraction(child, part_styles).is_some();
        if percent_width {
            record_child_style_read(child, "width");
        }
        // A Row measures a non-flex child with an UNBOUNDED max width, and a
        // Flutter `TextField` cannot be laid out that way: its
        // `InputDecorator` asserts "cannot have an unbounded width". A direct
        // Row `HostInput` already lowers through its own fallback `Expanded`
        // (see `emit_host_input`), but a field one container deeper -- the
        // shape `Row [ editor-body ] { Column { ... } Box { Text, HostInput } }`
        // that NoteEditor authors -- inherited the unbounded width through the
        // `Box` and threw on every layout pass.
        //
        // The same rule therefore applies one level up: a Row child whose
        // subtree holds a field that nothing re-bounds takes its share of the
        // row through `Expanded`, exactly as the field would have on its own.
        // That is also the shape every other backend draws -- a SwiftUI
        // `TextField` is greedy in an `HStack`, so its `VStack` is too.
        // Gated on `direct_row_accepts_flex` like every other wrapper here: an
        // `Expanded` under an unbounded Row is a different runtime error.
        let bounds_input = flex.is_none()
            && !percent_width
            && ctx.direct_row_child
            && ctx.direct_row_accepts_flex
            && !matches!(child.tag.as_str(), "HostInput" | "Input")
            && subtree_needs_bounded_width(child, part_styles);
        // This children list owns the explicit flex wrapper. Do not also let
        // HostInput synthesize its default Expanded around the same TextField.
        let child_ctx = TableCtx {
            // Preserve the Row marker for fill-width leaves so the shared
            // leaf wrapper does not also add SizedBox(double.infinity).
            // HostInput recognizes that same declaration and suppresses its
            // own fallback Expanded below.
            //
            // A child wrapped for `bounds_input` is NOT a direct Row child
            // any more: the `Expanded` hands it a finite width, so its own
            // container computes `width_bounded` and its nested Rows accept
            // flex again.
            direct_row_child: ctx.direct_row_child
                && ((flex.is_none() && !bounds_input) || percent_width),
            fill_width_owned_by_parent: percent_width,
            direct_wrap_child: false,
            direct_column_child: ctx.direct_column_child && flex.is_none(),
            ..ctx
        };
        let sub = emit_widget_tree(child, indent, part_styles, component, emits, child_ctx)?;
        let sub = sub.trim_end_matches('\n');
        // A direct `Row` child (e.g. the app-shell's `main` column,
        // `flex-grow: 1`) needs to be `Expanded` for its declared
        // `flex-grow` to mean anything in Flutter — and, per the same
        // #13429 crash this fix addresses, for the REST of the top-level
        // layout to have a bounded width at all (the sibling that ISN'T
        // `Expanded` relies on the `Row`'s normal shrink-to-content
        // behaviour instead). `Expanded` is a compile error outside a
        // `Row`/`Column`, hence the `ctx.direct_row_child` gate.
        // UI59 §11 (#14857): a Flutter `Row` measures a non-flexible child
        // with an UNBOUNDED max width, so a `Text` never wraps -- it extends
        // the row until the row overflows and throws
        // `A RenderFlex overflowed by N pixels`. Compose starves a sibling to
        // zero for the same authored layout; Flutter is the louder of the two.
        //
        // `Flexible` with the default loose fit is the mechanism: the child
        // may take up to its share and measures to its content when smaller,
        // so a short Text is unaffected and a long one wraps instead of
        // overrunning. Only a `Text`, because a Text is the child that can
        // REFLOW -- a container's intrinsic width is its content's.
        //
        // Gated on `direct_row_accepts_flex` for the same reason `Expanded`
        // is: a `Row` that is itself a non-flex child of another `Row` is laid
        // out unbounded, and `Flexible` inside it is a runtime error.
        let flexible;
        let expanded;
        let sub: &str = match flex {
            Some(flex) => {
                expanded = format!("Expanded(flex: {flex}, child: {sub})");
                &expanded
            }
            None if percent_width => {
                let fraction = part_percent_width_fraction(child, part_styles)
                    .expect("percentage width was checked above");
                expanded = if fraction == 1.0 {
                    format!("Expanded(child: {sub})")
                } else {
                    format!("Expanded(flex: {}, child: {sub})", fraction_flex(fraction))
                };
                &expanded
            }
            None if bounds_input => {
                expanded = format!("Expanded(child: {sub})");
                &expanded
            }
            None if ctx.direct_row_child && ctx.direct_row_accepts_flex && child.tag == "Text" => {
                flexible = format!("Flexible(child: {sub})");
                &flexible
            }
            None => sub,
        };
        out.push_str(sub);
        out.push_str(",\n");
        i += 1;
    }
    Ok(out)
}

/// Lower a `For` that sits directly inside a parent's `children: [...]`
/// list to a Dart **collection spread** — `...<coll>.asMap().entries
/// .map((entry) { final <idx> = entry.key; final <as> = entry.value;
/// return <body>; })` — so the mapped widgets flatten into the parent's
/// child list and the PARENT (Row vs Column) decides orientation.
///
/// This is the Bug-A fix. The standalone `Column(children: …map()
/// .toList())` form (in [`emit_for_dart`]) is kept ONLY for a `For` that
/// is not a direct child of a Row/Column children-list (single-child
/// parents, the layout root).
///
/// When this `For` is in *cell position* (its index binding names the
/// column, and the surrounding [`TableCtx`] carries a `columnWidths`
/// slot), the index is threaded into `ctx.cell_index` so the cell
/// `Container` deeper down picks up `width: columnWidths[<idx>]`.
fn emit_for_spread(
    node: &LayoutNode,
    indent: usize,
    part_styles: &HashMap<String, String>,
    component: &str,
    emits: &[EmitDecl],
    ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);

    let coll_expr = for_collection_expr(node);
    let as_name = find_keyword_prop(node, "as")
        .map(to_camel_case_first_lower)
        .unwrap_or_else(|| "item".to_string());
    let index_name = find_keyword_prop(node, "index").map(to_camel_case_first_lower);

    // Thread the column index into the body so a cell Container can read
    // `columnWidths[<idx>]`. Only meaningful when an `index:` binding is
    // present and the table carries a column-widths slot.
    let body_ctx = TableCtx {
        // #15166 -- the threaded style is TEXT, and a `For` REBINDS the
        // identifiers inside it. Carrying it across would both change this
        // loop's shape (the emitters choose `(_)` vs `(item)` by scanning
        // the emitted body for those identifiers) and make the input's copy
        // evaluate a predicate against the loop's binding while the
        // enclosing merge evaluates it against the outer one -- so the
        // editor and the cell would disagree at runtime. `emit_host_table`
        // resets it for the same reason.
        inherited_text_style: None,
        cell_index: match (&index_name, ctx.column_widths_slot) {
            (Some(idx), Some(_)) => Some(idx.as_str()),
            _ => ctx.cell_index,
        },
        for_item: Some(as_name.as_str()),
        for_index: index_name.as_deref().or(ctx.for_index),
        ..ctx
    };

    let body_pad = indent + 4;
    let body = for_body_widget(node, body_pad, part_styles, component, emits, body_ctx)?;
    let body_trimmed = body.trim_start();
    let uses_item = dart_source_references_identifier(body_trimmed, &as_name);

    match index_name {
        Some(idx) if dart_source_references_identifier(body_trimmed, &idx) => {
            let item_binding = if uses_item {
                format!("{}final {as_name} = entry.value;\n", " ".repeat(indent + 2))
            } else {
                String::new()
            };
            Ok(format!(
                "{pad}...{coll}.asMap().entries.map((entry) {{\n\
                 {p2}final {idx} = entry.key;\n\
                 {item_binding}\
                 {p2}return {body};\n\
                 {pad}}})\n",
                coll = coll_expr,
                idx = idx,
                body = body_trimmed,
                p2 = " ".repeat(indent + 2),
            ))
        }
        Some(_) | None => Ok(format!(
            "{pad}...{coll}.map(({parameter}) => {body})\n",
            coll = coll_expr,
            parameter = if uses_item { as_name.as_str() } else { "_" },
            body = body_trimmed,
        )),
    }
}

fn dart_source_references_identifier(source: &str, identifier: &str) -> bool {
    source.match_indices(identifier).any(|(start, _)| {
        let before = source[..start].chars().next_back();
        let after = source[start + identifier.len()..].chars().next();
        !before.is_some_and(is_dart_identifier_char) && !after.is_some_and(is_dart_identifier_char)
    })
}

fn is_dart_identifier_char(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '_' | '$')
}

/// Resolve a `For`'s `each:` prop to its Dart collection expression.
///
/// `each:` may be a `SlotRef` (lowered to its camelCase name), an
/// `Expr` (passed through verbatim — author-controlled), or a UI29 §3.4
/// `Keyword` that names an enclosing `For`'s `as:`/`index:` binding
/// (also camelCased). Falls back to `<dynamic>[]` so the file
/// type-checks if validation was somehow skipped.
fn for_collection_expr(node: &LayoutNode) -> String {
    match node.props.iter().find(|p| p.name == "each") {
        Some(p) => match &p.value {
            LayoutPropValue::SlotRef(s) => to_camel_case_first_lower(s),
            LayoutPropValue::Expr(text) => text.clone(),
            LayoutPropValue::Keyword(name) => to_camel_case_first_lower(name),
            _ => "<dynamic>[]".to_string(),
        },
        None => "<dynamic>[]".to_string(),
    }
}

/// Render a `For`'s body as a single Dart widget expression (indented
/// to `body_pad`), suitable as the `=> <body>` of an arrow map or the
/// `return <body>;` of a block map. Empty body → `const
/// SizedBox.shrink()`; single child → recurse; multiple children →
/// wrap in a `Column`.
fn for_body_widget(
    node: &LayoutNode,
    body_pad: usize,
    part_styles: &HashMap<String, String>,
    component: &str,
    emits: &[EmitDecl],
    ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    if node.children.is_empty() {
        return Ok(format!("{}const SizedBox.shrink()", " ".repeat(body_pad)));
    }
    if node.children.len() == 1 {
        let child = &node.children[0];
        return Ok(
            emit_widget_tree(child, body_pad, part_styles, component, emits, ctx)?
                .trim_end_matches('\n')
                .to_string(),
        );
    }
    let inner = emit_paired_children(
        &node.children,
        body_pad + 4,
        part_styles,
        component,
        emits,
        ctx,
    )?;
    Ok(format!(
        "{}Column(children: [\n{}{}])",
        " ".repeat(body_pad),
        inner,
        " ".repeat(body_pad + 2),
    ))
}

/// Lower a UI29 `For` (§3.1) to a Dart `Column` whose `children:`
/// list is built by mapping over the iterated collection.
///
/// Three shapes, depending on which optional bindings are present:
///
/// | `For` shape                       | Dart output                                         |
/// |-----------------------------------|-----------------------------------------------------|
/// | `For ( each: X, as: y )`          | `Column(children: X.map((y) => <body>).toList())`   |
/// | `For ( each: X, as: y, index: i)` | `Column(children: X.asMap().entries.map((entry) {`  |
/// |                                   | `  final i = entry.key;`                            |
/// |                                   | `  final y = entry.value;`                          |
/// |                                   | `  return KeyedSubtree(key: ValueKey(i), child: <body>);`|
/// |                                   | `}).toList())`                                      |
///
/// The wrapping `KeyedSubtree` carrying `ValueKey(i)` is what gives
/// Flutter's element tree a stable identity for each iteration —
/// roughly the equivalent of React's `key={i}` (UI28-1 §5
/// performance property). Without it, Flutter's diff would mis-
/// associate widget state when rows reorder.
///
/// `each:` may be a `SlotRef` (lowered to its camelCase name) or an
/// `Expr` (passed through verbatim — author-controlled). A defensive
/// fall-back to `<dynamic>[]` keeps the file type-checking when the
/// validator somehow allowed a bad shape.
fn emit_for_dart(
    node: &LayoutNode,
    indent: usize,
    part_styles: &HashMap<String, String>,
    component: &str,
    emits: &[EmitDecl],
    ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);

    let coll_expr = for_collection_expr(node);

    // `as:` — required, always a Keyword per UI29 §3.1. Defensive
    // fallback to `item` matches SwiftUI.
    let as_name = find_keyword_prop(node, "as")
        .map(to_camel_case_first_lower)
        .unwrap_or_else(|| "item".to_string());

    // `index:` — optional, always a Keyword when present.
    let index_name = find_keyword_prop(node, "index").map(to_camel_case_first_lower);
    let body_ctx = TableCtx {
        // #15166 -- the threaded style is TEXT, and a `For` REBINDS the
        // identifiers inside it. Carrying it across would both change this
        // loop's shape (the emitters choose `(_)` vs `(item)` by scanning
        // the emitted body for those identifiers) and make the input's copy
        // evaluate a predicate against the loop's binding while the
        // enclosing merge evaluates it against the outer one -- so the
        // editor and the cell would disagree at runtime. `emit_host_table`
        // resets it for the same reason.
        inherited_text_style: None,
        for_item: Some(as_name.as_str()),
        for_index: index_name.as_deref().or(ctx.for_index),
        ..ctx
    };

    // Body is the children of the For.
    let body_pad = indent + 6;
    let body = for_body_widget(node, body_pad, part_styles, component, emits, body_ctx)?;
    let body_trimmed = body.trim_start();
    let uses_item = dart_source_references_identifier(body_trimmed, &as_name);

    match index_name {
        Some(idx) => {
            // Indexed form: enumerate via .asMap().entries, bind key+value,
            // wrap the body in a KeyedSubtree so the index becomes the
            // element-tree stable key (UI28-1 §5).
            let item_binding = if uses_item {
                format!("{}final {as_name} = entry.value;\n", " ".repeat(indent + 2))
            } else {
                String::new()
            };
            Ok(format!(
                "{pad}Column(children: {coll}.asMap().entries.map((entry) {{\n\
                 {p2}final {idx} = entry.key;\n\
                 {item_binding}\
                 {p2}return KeyedSubtree(key: ValueKey({idx}), child: {body});\n\
                 {pad}}}).toList())\n",
                coll = coll_expr,
                idx = idx,
                body = body_trimmed,
                p2 = " ".repeat(indent + 2),
            ))
        }
        None => {
            // Plain form: single-arg arrow function returning the body.
            // No key — the author opted out by not binding `index:`.
            Ok(format!(
                "{pad}Column(children: {coll}.map(({parameter}) => {body}).toList())\n",
                coll = coll_expr,
                parameter = if uses_item { as_name.as_str() } else { "_" },
                body = body_trimmed,
            ))
        }
    }
}

/// Lower a UI29 `If` (§3.2) — optionally paired with a following
/// `Else` sibling — to a Dart ternary returning a Widget.
///
/// | shape                   | Dart                                       |
/// |-------------------------|--------------------------------------------|
/// | `If { then }`           | `(<cond>) ? <then> : const SizedBox.shrink()` |
/// | `If { then } Else { e }`| `(<cond>) ? <then> : <else>`              |
///
/// `<cond>` is the camelCased name for a `SlotRef`, or the
/// expression source text verbatim for an `Expr` (author-controlled),
/// wrapped in the generated `_mosaicTruthy` conversion so text, number,
/// list, record, and boolean values all produce a Dart `bool`.
/// The ternary's branches are recursed through [`emit_widget_tree`]
/// so nested `If`/`Else` still pairs naturally.
///
/// Empty branches collapse to `const SizedBox.shrink()` so the
/// ternary always returns a concrete Widget.
fn emit_if_dart(
    if_node: &LayoutNode,
    else_node: Option<&LayoutNode>,
    indent: usize,
    part_styles: &HashMap<String, String>,
    component: &str,
    emits: &[EmitDecl],
    ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);

    // `when:` — required. `validate_if_node` guarantees SlotRef or
    // Expr; fall back to `false` so the file compiles even if
    // validation was skipped.
    let cond_expr = match if_node.props.iter().find(|p| p.name == "when") {
        Some(p) => match &p.value {
            LayoutPropValue::SlotRef(s) => to_camel_case_first_lower(s),
            LayoutPropValue::Expr(text) => text.clone(),
            _ => "false".to_string(),
        },
        None => "false".to_string(),
    };

    let then_fill = branch_fill_width_leaf(&if_node.children, part_styles);
    let else_fill = else_node.and_then(|node| branch_fill_width_leaf(&node.children, part_styles));
    let fill_width = ctx.direct_row_child
        && ctx.direct_row_accepts_flex
        && then_fill.is_some()
        && else_fill.is_some();
    let branch_ctx = TableCtx {
        fill_width_owned_by_parent: fill_width,
        ..ctx
    };

    let body_pad = indent + 2;
    let then_branch = render_branch(
        &if_node.children,
        body_pad,
        part_styles,
        component,
        emits,
        branch_ctx,
    )?;
    let else_branch = match else_node {
        Some(en) => render_branch(
            &en.children,
            body_pad,
            part_styles,
            component,
            emits,
            branch_ctx,
        )?,
        None => "const SizedBox.shrink()".to_string(),
    };

    let ternary = format!(
        "(_mosaicTruthy({cond})) ? {then_b} : {else_b}",
        cond = cond_expr,
        then_b = then_branch,
        else_b = else_branch,
    );

    // A toggled panel (e.g. Notes' `notes-editor`/`notes-empty` pair —
    // "show the editor when a note is selected, else an empty-state
    // message") commonly declares `flex-grow` on BOTH branches so the
    // panel keeps the same layout weight regardless of which one is
    // showing. Mirrors the plain-child `flex-grow` → `Expanded` wrap in
    // `emit_paired_children` (mosaic-emit-flutter issue #13429) for the
    // ternary case, which that fix didn't reach — `render_branch`'s
    // single-child shape means each branch's own styled node is
    // available here, so we check both and prefer whichever is set.
    let flex = branch_flex_grow(&if_node.children, part_styles)
        .or_else(|| else_node.and_then(|en| branch_flex_grow(&en.children, part_styles)));
    if fill_width {
        // The conditional owns one Row slot, so one Expanded can represent
        // both mutually exclusive 100%-width branches. Attribute the read to
        // each branch leaf rather than the If/Else control nodes.
        record_child_style_read(then_fill.expect("checked above"), "width");
        record_child_style_read(else_fill.expect("checked above"), "width");
    }
    let shrinkable = branch_can_shrink(&if_node.children)
        || else_node
            .map(|node| branch_can_shrink(&node.children))
            .unwrap_or(false);
    let body = if ctx.direct_row_child {
        match flex {
            Some(f) => format!("Expanded(flex: {f}, child: {ternary})"),
            None if fill_width => format!("Expanded(child: {ternary})"),
            // The conditional occupies one Row slot whichever branch is
            // taken, so the wrap is decided from the branches: if either
            // can give back width, the slot can.
            None if shrinkable && ctx.direct_row_accepts_flex => {
                format!("Flexible(child: {ternary})")
            }
            None => ternary,
        }
    } else {
        ternary
    };
    Ok(format!("{pad}({body})\n"))
}

/// Whether a conditional branch can give width back to its Row.
///
/// Two shapes can, and they are the two the emitter already produces:
///
/// - **A multi-widget branch**, which `render_branch` represents as a
///   `Column`. Keeping that Column bounded is what the original rule was
///   for: without it the Column takes the Row's full width.
/// - **A single `Text`**, which shrinks by wrapping or ellipsising. This
///   is the shape the original rule missed, and it is the common one:
///   `If ( when: .. ) { Text .. }` is a single-child branch, so
///   `children.len() > 1` was false and the `Text` never got its
///   `Flexible`. TaskApp's task row is five such conditionals, which is
///   why it overflowed by a figure that did not move across three
///   attempts at the surrounding layout.
///
/// An absent `else` renders as `const SizedBox.shrink()` and is left out
/// of the decision by the caller: it is already zero-width, so it neither
/// needs nor is harmed by a `Flexible`.
///
/// Anything else (an `Icon`, a sized `Box`) reports `false`. Being wrong
/// in that direction costs nothing but the wrap; being wrong the other way
/// hands a fixed-size widget a loose constraint it did not ask for.
fn branch_can_shrink(children: &[LayoutNode]) -> bool {
    match children {
        [] => false,
        [only] => only.tag == "Text",
        _ => true,
    }
}

/// A conditional branch's `flex-grow`, read from its single styled child
/// node (mirrors `render_branch`'s own single-child special case — a
/// multi-child branch has no one node to attribute `flex-grow` to, so it
/// contributes `None`). See [`part_flex_grow`]'s doc comment for why this
/// is a freeform, defensively-parsed CSS-shape prop.
fn branch_flex_grow(children: &[LayoutNode], part_styles: &HashMap<String, String>) -> Option<u32> {
    match children {
        [only] => part_flex_grow(only, part_styles),
        _ => None,
    }
}

/// The single leaf in a conditional branch when it asks to fill 100% width.
/// Both sides must return a node before `emit_if_dart` can safely make their
/// shared Row slot tight; otherwise the wrapper would change the sizing of a
/// branch that did not opt in.
fn branch_fill_width_leaf<'a>(
    children: &'a [LayoutNode],
    part_styles: &HashMap<String, String>,
) -> Option<&'a LayoutNode> {
    let [only] = children else {
        return None;
    };
    matches!(
        only.tag.as_str(),
        "Text" | "HostInput" | "Input" | "HostButton"
    )
    .then_some(only)
    .filter(|node| part_has_fill_width(node, part_styles))
}

/// Render a single conditional branch (the body of an `If` or `Else`)
/// as a single-Widget expression suitable as a ternary operand.
///
/// - Empty body → `const SizedBox.shrink()`
/// - Single child → recurse, trimming the trailing newline
/// - Multiple children → wrap in `Column(children: [...])`
fn render_branch(
    children: &[LayoutNode],
    indent: usize,
    part_styles: &HashMap<String, String>,
    component: &str,
    emits: &[EmitDecl],
    ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    if children.is_empty() {
        return Ok("const SizedBox.shrink()".to_string());
    }
    if children.len() == 1 {
        let s = emit_widget_tree(&children[0], indent, part_styles, component, emits, ctx)?;
        return Ok(s.trim_end_matches('\n').trim_start().to_string());
    }
    // A multi-widget branch introduces its own Column. The branch's widgets
    // are therefore direct children of that Column, not of the Row/Stack that
    // contains the conditional expression. Carrying the outer context through
    // here can emit Expanded(TextField(...)) under an unbounded-height Column,
    // which Flutter rejects at layout time.
    let child_ctx = TableCtx {
        direct_row_child: false,
        direct_column_child: false,
        direct_stack_child: false,
        ..ctx
    };
    let inner = emit_paired_children(
        children,
        indent + 2,
        part_styles,
        component,
        emits,
        child_ctx,
    )?;
    Ok(format!(
        "Column(children: [\n{}{}])",
        inner,
        " ".repeat(indent),
    ))
}

/// Render a container's part-style props as inline Flutter
/// `Container` properties: `color: Color(0xFFRRGGBB), padding:
/// EdgeInsets.all(N)`, etc.
fn style_to_container_args(style_props: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    for prop in style_props.split(';') {
        let prop = prop.trim();
        if prop.is_empty() {
            continue;
        }
        if let Some(arg) = style_prop_to_container_arg(prop) {
            parts.push(arg);
        }
    }
    parts.join(", ")
}

/// The `BoxDecoration(..)` arguments, in emission order, shared by BOTH of
/// this emitter's box writers.
///
/// `emit_container` and `flutter_box_style` computed these separately, and
/// every time the two drifted a product lost something:
///
///   - #15225: `border-radius` was taught to one writer and not the other.
///   - #15246: the gap that survived it -- containers rendered square, and a
///     comment in the FIXED writer claimed the other one handled it.
///   - #15249: padding, wrong in two DIFFERENT ways at once (`EdgeInsets.all`
///     collapsed it here, `symmetric(horizontal:)` dropped the vertical axis
///     there).
///
/// Qt, XAML, SwiftUI and React each lower a part's box in one place, and none
/// of them has had this class of bug. So the decoration now has one writer
/// too, and a property taught to it is taught to both callers at once.
///
/// The background is passed in rather than computed here: the two callers
/// genuinely disagree about it. `emit_container` omits `color:` entirely when
/// nothing authored a background and defaults to `Colors.transparent`;
/// `flutter_box_style` always emits it and defaults to `null`. Folding that
/// into one rule would change what is emitted, which this refactor must not
/// do -- so it stays the callers' business, and only the ORDER is shared.
/// Does this part have a border to draw?
///
/// ONE expression, asked by both the wrapper gate in `emit_container` and the
/// border arm of `flutter_decoration_parts`. They were separate and textually
/// identical, which is precisely how #15225/#15246/#15249 happened: two copies
/// of one question, and a change to either alone is a silent divergence. A
/// reviewer flagged the substitution as unproven, and proving the two matched
/// today would not stop them drifting tomorrow.
fn flutter_has_border(props: &HashMap<String, String>, layers: &[StateLayer]) -> bool {
    style_prop(props, "border-width").is_some()
        || layers.iter().any(|layer| layer.border_width.is_some())
        // UI79 -- a part whose ONLY border is per-edge must still take the
        // decoration path, or the edge reaches nothing.
        || per_edge_border_expr(props).is_some()
}

fn flutter_decoration_parts(
    props: &HashMap<String, String>,
    layers: &[StateLayer],
    background: Option<String>,
    elevation: Option<ElevationTier>,
) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(background) = background {
        parts.push(format!("color: {background}"));
    }

    let base_border_color = style_prop(props, "border-color").and_then(|v| css_color_to_dart(v));
    let base_border_width = style_prop(props, "border-width").map(|v| parse_pixel_value(v));
    if flutter_has_border(props, layers) {
        let border_color = state_color_expr(
            layers,
            |layer| layer.border_color.as_ref(),
            base_border_color.as_deref().unwrap_or("Colors.transparent"),
        );
        let border_width = state_color_expr(
            layers,
            |layer| layer.border_width.as_ref(),
            base_border_width.as_deref().unwrap_or("0"),
        );
        parts.push(
            // UI79 -- a per-edge declaration replaces the all-four form for
            // the whole border, filling unauthored sides from the shorthand.
            per_edge_border_expr(props).unwrap_or_else(|| {
                format!("border: Border.all(color: {border_color}, width: {border_width})")
            }),
        );
    }

    // Gated on a UNIFORM border. Flutter's `Border.paint` throws "A
    // borderRadius can only be given on borders with uniform colors" the
    // moment a non-uniform `Border(...)` carries one, taking out the widget
    // and everything above it in any debug or profile build -- and
    // `per_edge_border_expr` emits exactly that non-uniform form.
    if per_edge_border_expr(props).is_none() {
        if let Some(radius) = flutter_border_radius(props) {
            record_style_read("border-radius");
            parts.push(format!("borderRadius: BorderRadius.circular({radius})"));
        }
    }

    // Taken as a parameter, NOT recomputed. `emit_container`'s wrapper gate
    // already tests its own `elevation` binding, so recomputing here would be
    // two evaluations of one question -- the same shape as the border guard
    // above, and the same shape that produced #15225/#15246/#15249. Proving
    // they agree today is not the point; they cannot disagree tomorrow.
    if let Some(tier) = elevation {
        parts.push(format!("boxShadow: [{}]", tier.box_shadow_dart()));
    }
    parts
}

/// A part's padding resolved PER EDGE, the way CSS resolves it: a longhand
/// wins over the shorthand, edge by edge, and an edge nobody mentions is zero.
///
/// Returned in Flutter's `fromLTRB` order.
///
/// Before this existed, every one of this emitter's padding writers took a
/// single value: `emit_container` fanned it to all four edges with
/// `EdgeInsets.all`, and the styled-box writer emitted
/// `EdgeInsets.symmetric(horizontal: N)` -- whose omitted axis defaults to
/// ZERO, so a box authoring vertical padding rendered with none (#15249).
/// Neither could express `task-detail`'s `15 / 16 / 16 / 47`.
fn flutter_padding_edges(props: &HashMap<String, String>) -> Option<[String; 4]> {
    const EDGES: [&str; 4] = [
        "padding-left",
        "padding-top",
        "padding-right",
        "padding-bottom",
    ];
    let short = style_prop(props, "padding");
    if short.is_none() && !EDGES.iter().any(|name| has_style_prop(props, name)) {
        return None;
    }
    let resolve = |name: &str| {
        style_prop(props, name)
            .or(short)
            .map(|value| parse_pixel_value(value))
            .unwrap_or_else(|| "0".to_string())
    };
    Some([
        resolve(EDGES[0]),
        resolve(EDGES[1]),
        resolve(EDGES[2]),
        resolve(EDGES[3]),
    ])
}

/// Render resolved edges as the narrowest `EdgeInsets` that says the same
/// thing -- `all` when the four agree, so the common case stays readable,
/// and `fromLTRB` only when they genuinely differ.
fn flutter_edge_insets(edges: &[String; 4], constant: bool) -> String {
    let prefix = if constant { "const " } else { "" };
    if edges.iter().all(|edge| edge == &edges[0]) {
        format!("{prefix}EdgeInsets.all({})", edges[0])
    } else {
        format!(
            "{prefix}EdgeInsets.fromLTRB({}, {}, {}, {})",
            edges[0], edges[1], edges[2], edges[3]
        )
    }
}

/// Translate one `key: value` CSS-shape style prop into the matching
/// Flutter `Container` property. Best-effort coverage; unknown props
/// produce `None` and are silently dropped (TODO: surface as Dart
/// comments).
fn style_prop_to_container_arg(prop: &str) -> Option<String> {
    let (key, value) = prop.split_once(':')?;
    let key = key.trim();
    let value = value.trim().trim_matches('"');
    if matches!(
        key,
        "padding" | "width" | "height" | "min-height" | "background-color" | "color"
    ) {
        record_style_read(key);
    }
    match key {
        "padding" => Some(format!(
            "padding: const EdgeInsets.all({})",
            parse_pixel_value(value)
        )),
        // #15213 -- decline a relative length rather than collapsing to 0.
        "width" => fixed_pixel_length(value).map(|v| format!("width: {v}")),
        "height" => fixed_pixel_length(value).map(|v| format!("height: {v}")),
        "min-height" => Some(format!(
            "constraints: const BoxConstraints(minHeight: {})",
            parse_pixel_value(value)
        )),
        "background-color" | "color" => css_color_to_dart(value).map(|c| format!("color: {c}")),
        _ => None,
    }
}

/// Parse a CSS-style pixel value (`"18px"` or `"18"`) to a bare
/// Dart numeric expression. Defaults to `0` on parse failure rather
/// than panicking — generated source still type-checks.
fn parse_pixel_value(s: &str) -> String {
    let s = s.trim().trim_end_matches("px");
    // Three ways an authored length breaks the generated app, all of which
    // fall back to `0` -- the same answer this function has always given
    // for input it cannot read. The contract is that generated Dart still
    // compiles and still builds; a length is never worth breaking that for.
    //
    //  1. NOT FINITE. `f64::parse` accepts `inf`, `NaN` and overflowing
    //     literals like `1e400`, and `{f}` prints them as bare Dart
    //     identifiers that do not compile.
    //
    //  2. TOO LARGE. Rust's `Display` for f64 never uses exponent
    //     notation, so a finite `1e300` expands to a 301-DIGIT bare
    //     literal. Dart rejects that outright -- "the integer literal is
    //     being used as a double, but can't be represented as a 64-bit
    //     double without overflow or loss of precision" -- so one authored
    //     value stops the whole app compiling.
    //
    //  3. NEGATIVE (#15160). This one type-checks and then THROWS. Every
    //     property that reaches this function is non-negative geometry --
    //     gap, padding, width, height, min-height, border-width,
    //     border-radius, font-size, stroke width -- and CSS forbids a
    //     negative for each. Flutter is harsher than "forbids": a width
    //     reaching `BorderSide` hits its `assert(width >= 0.0)` and takes
    //     out the widget and everything above it in the tree, in any debug
    //     or profile build. Four `Border.all` / `BorderSide` writers took
    //     their width from here unguarded.
    //
    //     Audited before centralising: no margin, inset, offset or
    //     letter-spacing is lowered through this function, so nothing that
    //     legitimately admits a negative loses one. (`top`/`left`/`right`/
    //     `bottom` appear nearby only as per-edge BORDER names.)
    const MAX_EXACT_INT: f64 = 9_007_199_254_740_992.0; // 2^53
    s.parse::<f64>()
        .ok()
        .filter(|f| f.is_finite() && *f >= 0.0 && f.abs() <= MAX_EXACT_INT)
        // IEEE `-0.0 >= 0.0` is true, and Rust prints it as `-0`. Dart
        // reads that as `-0.0`, which does satisfy `assert(width >= 0.0)`
        // -- so it is not a crash -- but it puts a `width: -` in generated
        // source from a legal input, which is precisely what the tests
        // here assert can never happen. Normalise the sign rather than
        // leave the invariant weaker than it reads.
        .map(|f| {
            if f == 0.0 {
                "0".to_string()
            } else {
                format!("{f}")
            }
        })
        .unwrap_or_else(|| "0".to_string())
}

/// A fixed pixel length, or `None` for anything relative (a `%` value, most
/// notably) that has no meaningful fixed-pixel translation.
///
/// Only used for the `Row`/`Column`/`Stack` width/height wrapper (#13429):
/// a CSS `width: 100%` on a part like `title-block` means "fill my parent",
/// but that part's parent is a `Row`, where `100%` has no well-defined
/// pixel value to hand a `SizedBox` — `parse_pixel_value`'s "unparseable →
/// 0" fallback would collapse the whole subtree into a zero-width box
/// instead (a real regression this fix caught via a real `flutter test`
/// render: `title-block`'s content overflowed a 0-width `SizedBox`). Silently
/// not applying the width, leaving the child to size itself as it always
/// did before this wrapper existed, is the correct behaviour here.
fn fixed_pixel_length(s: &str) -> Option<String> {
    let trimmed = s.trim();
    // #15213 -- decline EVERY length that is not a plain pixel value, not
    // just `%` and negatives. `100vh`, `max-content`, `auto`, `calc(...)`
    // and `12rem` all fell through to `parse_pixel_value`'s `0`, which is
    // the exact collapse this function exists to prevent: VisiCalc's root
    // `Column [workbook]` authors `height: 100vh` and emitted
    // `Container(height: 0)`, so the entire app rendered as nothing on
    // Flutter.
    //
    // A positive test, so a unit nobody has thought of yet declines by
    // default rather than collapsing a subtree.
    let body = trimmed.strip_suffix("px").unwrap_or(trimmed).trim();
    if body.is_empty()
        || !body
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b'.' || b == b'-')
    {
        return None;
    }
    // Derive the answer from a real PARSE rather than delegating to
    // `parse_pixel_value`. The charset gate admits shapes that still fail to
    // parse -- `1-2`, `1.2.3`, `.`, `100 ` once `px` is stripped -- and
    // delegating answered `0` for each, which is the very collapse this
    // function exists to prevent, reached through a narrower door.
    const MAX_EXACT_INT: f64 = 9_007_199_254_740_992.0;
    let parsed = body
        .parse::<f64>()
        .ok()
        .filter(|f| f.is_finite() && *f >= 0.0 && f.abs() <= MAX_EXACT_INT)?;
    //
    // A NEGATIVE declines here too (#15160). Handing this site
    // `parse_pixel_value`'s `0` for one turned `width: -5px` on a Row part
    // from `SizedBox(width: -5)` -- which trips Flutter's
    // `debugAssertIsValid` LOUDLY -- into `SizedBox(width: 0)`, which
    // silently eats the subtree. The `>= 0.0` filter keeps that declining,
    // and `%` can no longer reach the parse at all.
    Some(if parsed == 0.0 {
        "0".to_string()
    } else {
        format!("{parsed}")
    })
}

/// Translate a CSS hex / named colour to a Dart `Color(0xFFRRGGBB)`
/// expression. Returns `None` for unrecognised forms.
fn css_color_to_dart(s: &str) -> Option<String> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        // SECURITY -- validate the DIGITS, not just the length.
        //
        // This checked only `hex.len()` and then interpolated the text
        // straight into a Dart expression. The `.msl` grammar's
        // `HASH_COLOR` really is hex-only, but `style_value` also admits
        // a quoted STRING, which mosstyle passes through verbatim and
        // `parse_style_props` unquotes -- and quoted colours are
        // idiomatic in this repo. So `border-top-color: "#00)+E(/*"`
        // emitted `const Color(0x00)+E(/*)`, escaping the argument and
        // opening a comment that swallowed the next widget property.
        // That is code injection into generated Dart, reachable from any
        // authored stylesheet.
        //
        // Rejecting here rather than at each call site covers every
        // sink: background, color, border-color and UI79's four
        // per-edge colours all funnel through this one function, and a
        // `None` lands on each caller's existing fallback.
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let hex = hex.to_ascii_uppercase();
        if hex.len() == 6 {
            return Some(format!("const Color(0xFF{hex})"));
        }
        if hex.len() == 8 {
            return Some(format!("const Color(0x{hex})"));
        }
    }
    None
}

// `indent_extra` helper was removed when `emit_container`'s
// single-child Container branch was rewritten to format inline.
// The hole here is intentional — re-add if a future emitter needs
// the same indent-then-line shape.

// =====================================================================
// Styled cell / header-cell lowering (Bug B)
// =====================================================================

/// Split a joined `"key: value; key: value"` part-style string into a
/// `key → value` map. Both halves are trimmed; values keep their CSS
/// units (`22px`, `#3f3f46`) for downstream parsing.
/// UI79 -- per-edge borders.
///
/// Flutter is the one backend whose toolkit expresses this directly:
/// `Border(top: BorderSide(..), bottom: ..)` carries a colour AND a width
/// per side, so nothing has to be hand-drawn the way Compose's
/// `drawBehind` does.
///
/// Returns `None` when no edge is authored, which is what keeps every
/// existing part emitting the byte-identical `Border.all(..)` it does
/// today. When an edge IS authored, unauthored sides fall back to the
/// `border-width`/`border-color` shorthand -- the CSS cascade answer, and
/// UI79 §3 rule 3.
///
/// A matching `border-<edge>-style: solid` is consumed when this function
/// emits that edge. Other styles remain unread so the occurrence-aware
/// degradation reporter keeps them explicit (#12022).
fn lowered_solid_per_edge_style(
    props: &HashMap<String, String>,
    edge: &str,
    width: Option<&String>,
) -> bool {
    width
        .and_then(|value| strict_pixel_length(value))
        .is_some_and(|width| width > 0.0)
        && props
            .get(&format!("border-{edge}-style"))
            .is_some_and(|style| style.trim() == "solid")
}

fn per_edge_border_expr(m: &HashMap<String, String>) -> Option<String> {
    let edges = ["top", "right", "bottom", "left"];
    if !edges
        .iter()
        .any(|e| has_style_prop(m, &format!("border-{e}-width")))
    {
        return None;
    }
    // A negative width is tested on the AUTHORED text, not on the parsed
    // result. `parse_pixel_value` now rejects negatives centrally (#15160)
    // and answers `0`, so a check on its output can never fire -- reading
    // the raw value is what keeps this edge SKIPPED rather than silently
    // emitted as a zero-width side.
    //
    // The two answers differ: a skipped edge is omitted from `Border(..)`
    // entirely and renders as `BorderSide.none`, whereas a zero-width side
    // is a real side that happens to be invisible. (An earlier draft of
    // this comment said skipping "lets the shorthand cascade in" -- it does
    // not. The `continue` happens BEFORE the `fallback_w` lookup, so the
    // shorthand cascades only to edges that authored no width at all.)
    let authored_negative = |v: Option<&String>| v.is_some_and(|v| v.trim_start().starts_with('-'));
    let fallback_w = (!authored_negative(style_prop(m, "border-width")))
        .then(|| style_prop(m, "border-width").map(|v| parse_pixel_value(v)))
        .flatten();
    let fallback_c = style_prop(m, "border-color").and_then(|v| css_color_to_dart(v));
    let mut sides = Vec::new();
    for e in edges {
        let raw = style_prop(m, &format!("border-{e}-width"));
        // `BorderSide` asserts `width >= 0` at RUNTIME, so a negative
        // authored width type-checks and then throws in the app, taking
        // out the widget and everything above it. Skip the edge instead.
        if authored_negative(raw) {
            continue;
        }
        let w = raw
            .map(|v| parse_pixel_value(v))
            .or_else(|| fallback_w.clone());
        let Some(w) = w else { continue };
        if lowered_solid_per_edge_style(m, e, raw) {
            let style_name = format!("border-{e}-style");
            record_style_read(&style_name);
        }
        let c = style_prop(m, &format!("border-{e}-color"))
            .and_then(|v| css_color_to_dart(v))
            .or_else(|| fallback_c.clone())
            .unwrap_or_else(|| "Colors.transparent".to_string());
        sides.push(format!("{e}: BorderSide(color: {c}, width: {w})"));
    }
    if sides.is_empty() {
        return None;
    }
    Some(format!("border: Border({})", sides.join(", ")))
}

fn parse_style_props(style_props: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for prop in style_props.split(';') {
        if let Some((k, v)) = prop.split_once(':') {
            let k = k.trim();
            if k.is_empty() {
                continue;
            }
            map.insert(k.to_string(), v.trim().trim_matches('"').to_string());
        }
    }
    map
}

/// True when a part's base style declares anything that needs a real
/// `Container` decoration / sizing pass: a border, a background, an
/// explicit height/width, a text alignment, or `elevation` (UI41,
/// #12028 item 1 — `boxShadow` lives inside `BoxDecoration`, so a part
/// with ONLY `elevation` set still needs the decoration path, not the
/// lightweight `style_to_container_args` one, which can't express a
/// shadow at all). Plain parts (no visual styling) keep the lightweight
/// inline form in [`emit_container`].
fn part_has_decoration(style_props: &str) -> bool {
    let m = parse_style_props(style_props);
    has_style_prop(&m, "border-width")
        || has_style_prop(&m, "border-color")
        // UI79 -- without this a part whose ONLY border is per-edge takes
        // the lightweight inline path, which cannot express a decoration
        // at all, and the edge reaches nothing.
        || per_edge_border_expr(&m).is_some()
        || has_style_prop(&m, "background")
        || has_style_prop(&m, "background-color")
        || has_style_prop(&m, "height")
        || has_style_prop(&m, "width")
        || has_style_prop(&m, "text-align")
        || has_style_prop(&m, "elevation")
}

/// The two `elevation` tiers (UI41, issue #12028 item 1), mapped to a
/// Flutter `BoxShadow`. The vertical offsets (4 / 16) match
/// `mosaic-emit-xaml`'s `ElevationTier::translation_z`,
/// `mosaic-emit-compose`'s `dp()`, and `mosaic-emit-qt`'s
/// `shadowVerticalOffset`, so a `raised`/`overlay` part reads the same
/// "how far off the surface" intent on every backend; `blurRadius` is
/// tuned independently (8 / 24) so the shadow reads as a soft gradient
/// rather than a flat block — verified via a real `flutter test`
/// golden-image render (see this PR's CHANGELOG for the screenshot
/// narrative: the first attempt at `overlay` used blur 16, which
/// rendered as a solid grey bar, not a shadow).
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
    /// `(blurRadius, verticalOffset)` — `color` is the same `0x40000000`
    /// for both tiers (only depth/softness differ, matching every real
    /// `elevation` usage in this repo declaring `raised`, never a
    /// deliberately-darker shadow).
    fn shadow_params(self) -> (&'static str, &'static str) {
        match self {
            ElevationTier::Raised => ("8", "4"),
            ElevationTier::Overlay => ("24", "16"),
        }
    }

    /// The `BoxShadow(...)` Dart expression for this tier, ready to
    /// splice into a `boxShadow: [...]` list.
    fn box_shadow_dart(self) -> String {
        let (blur, offset) = self.shadow_params();
        format!("BoxShadow(color: const Color(0x40000000), blurRadius: {blur}, offset: const Offset(0, {offset}))")
    }

    /// The bare numeric elevation for Flutter's native Material
    /// `ButtonStyle.elevation` (`HostButton`'s idiomatic shadow —
    /// verified via a real `flutter analyze` + widget-test render that
    /// `ButtonStyle(elevation: WidgetStatePropertyAll(N))` renders a
    /// real, depth-scaling shadow; no `BoxShadow` involved here since
    /// Material buttons already have a first-class elevation concept).
    fn button_elevation(self) -> &'static str {
        match self {
            ElevationTier::Raised => "4.0",
            ElevationTier::Overlay => "16.0",
        }
    }
}

/// Read a part's `elevation` value (UI41, issue #12028 item 1) — the
/// signal that this element wants a native shadow. mosstyle's
/// `validate()` already restricts `elevation` to exactly
/// `raised`/`overlay` before this emitter ever sees it (any other value
/// is a hard compile error), so an unrecognized value here is treated
/// defensively as "no elevation" rather than panicking. Base props only
/// — matches every other backend's `part_elevation_tier`; no real part
/// conditions elevation on a state today.
fn elevation_tier(props: &HashMap<String, String>) -> Option<ElevationTier> {
    let tier = match style_prop(props, "elevation").map(String::as_str) {
        Some("raised") => Some(ElevationTier::Raised),
        Some("overlay") => Some(ElevationTier::Overlay),
        _ => None,
    };
    // The web-facing CSS shadow and the portable elevation token are authored
    // together. A supported elevation tier already emits equivalent native
    // depth, so its non-inset CSS companion is not a genuine style drop. Inset
    // shadows are drawing effects rather than elevation and remain explicit
    // degradation debt.
    if tier.is_some()
        && props
            .get("box-shadow")
            .is_some_and(|value| !value.to_ascii_lowercase().contains("inset"))
    {
        record_style_read("box-shadow");
    }
    tier
}

/// A node's own part's `flex-grow` value, or `None` when unset or
/// unparseable. `flex-grow` is a freeform CSS-shape prop like `width`/
/// `padding` — not restricted by mosstyle's `validate()` the way
/// `elevation` is — so a non-numeric value is treated defensively as "no
/// flex" rather than erroring.
///
/// Only meaningful for a node that is a direct child of a bounded `Row` or
/// `Column` children list. Flutter's `Expanded` is a compile error outside
/// those flex parents, so callers are responsible for checking the matching
/// direct-child and accepts-flex context flags.
fn part_flex_grow(node: &LayoutNode, part_styles: &HashMap<String, String>) -> Option<u32> {
    // This helper is also called by the PARENT while deciding whether to wrap
    // a child in `Expanded`. Attribute that read to the child occurrence, not
    // whichever parent scope happened to be active.
    let _style_scope = StyleNodeScope::enter(node, part_styles);
    let part = node.part_name.as_deref()?;
    let style_props = part_styles.get(part)?;
    let parsed = parse_style_props(style_props);
    let value = style_prop(&parsed, "flex-grow")?
        .trim()
        .parse::<f64>()
        .ok()?;
    Some(value.round().max(0.0) as u32)
}

/// Would `node`'s subtree put a text field under an unbounded max width if
/// `node` itself were measured with one?
///
/// A Flutter `TextField` sizes itself to its incoming max width; with none it
/// throws ("An InputDecorator ... cannot have an unbounded width"). The walk
/// answers that question for a non-flex Row child, which is exactly the
/// position a Row measures unbounded:
///
/// | node in the subtree                          | answer                    |
/// |----------------------------------------------|---------------------------|
/// | `HostInput` / `Input` with no fixed `width`  | yes                       |
/// | `HostNumberInput` (no width lowering at all) | yes                       |
/// | fixed `width` or `max-width` container       | no -- it re-bounds below  |
/// | horizontally scrolling `HostScroll`          | no -- unbounded by design |
/// | any other node                               | yes if any child says yes |
///
/// The horizontal-scroll row is a "no" because no wrapper above the scroll
/// view can bound what is inside it, so an `Expanded` there would change the
/// layout and fix nothing. `flex-grow` deeper down is NOT a re-bound: it only
/// becomes `Expanded` under a Row that is itself bounded, which is what the
/// caller is about to establish.
///
/// Pure: it reads styles without recording them, because deciding on a
/// wrapper is not a lowering of any of these properties.
fn subtree_needs_bounded_width(node: &LayoutNode, part_styles: &HashMap<String, String>) -> bool {
    let props = node
        .part_name
        .as_deref()
        .and_then(|part| part_styles.get(part))
        .map(|style| parse_style_props(style))
        .unwrap_or_default();
    let fixed_width = style_prop(&props, "width")
        .and_then(|value| fixed_pixel_length(value))
        .is_some();
    match node.tag.as_str() {
        "HostInput" | "Input" => !fixed_width,
        "HostNumberInput" => true,
        _ if fixed_width || part_max_width(node, part_styles).is_some() => false,
        "HostScroll" if ScrollAxis::of(node).scrolls_horizontally() => false,
        _ => node
            .children
            .iter()
            .any(|child| subtree_needs_bounded_width(child, part_styles)),
    }
}

/// True when the node carries any `state-when-*` predicate prop — the
/// signal that this box wants conditional (selected / editing) styling
/// folded in even if its base part is otherwise plain.
fn node_has_state_when(node: &LayoutNode) -> bool {
    node.props.iter().any(|p| p.name.starts_with("state-when-"))
}

/// Return a supported mosstyle `text-align` value without hiding unknown
/// spellings from the dropped-style audit.
fn supported_text_align(props: &HashMap<String, String>) -> Option<&str> {
    let value = props.get("text-align")?.trim().trim_matches('"').trim();
    matches!(value, "left" | "center" | "right" | "start" | "end").then(|| {
        record_style_read("text-align");
        value
    })
}

/// Map a supported mosstyle `text-align` value to a Flutter container/button
/// alignment. Directional start/end preserve the ambient text direction.
fn text_align_to_alignment(value: &str) -> &'static str {
    match value {
        "right" => "Alignment.centerRight",
        "center" => "Alignment.center",
        "start" => "AlignmentDirectional.centerStart",
        "end" => "AlignmentDirectional.centerEnd",
        _ => "Alignment.centerLeft",
    }
}

/// Map a supported mosstyle `text-align` value to Flutter's text layout enum.
fn text_align_to_text_align(value: &str) -> &'static str {
    match value {
        "right" => "TextAlign.right",
        "center" => "TextAlign.center",
        "start" => "TextAlign.start",
        "end" => "TextAlign.end",
        _ => "TextAlign.left",
    }
}

/// One conditional state layer on a styled box: the Dart predicate text
/// plus that state's resolved background + text colours (either may be
/// absent if the `state X { }` block didn't set them).
struct StateLayer {
    cond: String,
    /// Authored `opacity` for this state. Kept because Flutter expresses
    /// opacity as a wrapping WIDGET rather than a container argument (#14708),
    /// so it is consumed well away from the other fields here.
    opacity: Option<String>,
    background: Option<String>,
    text_color: Option<String>,
    border_color: Option<String>,
    border_width: Option<String>,
    padding: Option<String>,
}

fn state_layer(cond: String, style_props: &str) -> StateLayer {
    let m = parse_style_props(style_props);
    StateLayer {
        cond,
        opacity: style_prop(&m, "opacity").cloned(),
        background: style_prop(&m, "background")
            .or_else(|| style_prop(&m, "background-color"))
            .and_then(|v| css_color_to_dart(v)),
        text_color: style_prop(&m, "color").and_then(|v| css_color_to_dart(v)),
        border_color: style_prop(&m, "border-color").and_then(|v| css_color_to_dart(v)),
        border_width: style_prop(&m, "border-width").map(|v| parse_pixel_value(v)),
        padding: style_prop(&m, "padding").map(|v| parse_pixel_value(v)),
    }
}

fn slot_state_meta_key(part: &str, index: usize) -> String {
    format!("{SLOT_STATE_META_PREFIX}{part}\0{index}")
}

fn part_has_slot_state(part: &str, part_styles: &HashMap<String, String>) -> bool {
    part_styles.contains_key(&slot_state_meta_key(part, 0))
}

/// Collect UI49 slot-owned states in model declaration order, followed by
/// explicit `state-when-*` props in layout order. Folding from first to last
/// makes later enum axes win over earlier ones and keeps interaction or
/// structural predicates more specific than slot-driven styling.
fn collect_cell_state_layers(
    node: &LayoutNode,
    part: &str,
    part_styles: &HashMap<String, String>,
) -> Vec<StateLayer> {
    let mut layers = Vec::new();

    let mut index = 0usize;
    while let Some(meta) = part_styles.get(&slot_state_meta_key(part, index)) {
        let Some((state_key, cond)) = meta.split_once('\0') else {
            break;
        };
        if let Some(state_style) = part_styles.get(state_key) {
            layers.push(state_layer(cond.to_string(), state_style));
        }
        index += 1;
    }

    for prop in &node.props {
        let Some(state_name) = prop.name.strip_prefix("state-when-") else {
            continue;
        };
        let Some(state_style) = part_styles.get(&format!("{part}:{state_name}")) else {
            continue;
        };
        let cond = match &prop.value {
            LayoutPropValue::Expr(t) => t.clone(),
            LayoutPropValue::SlotRef(s) => to_camel_case_first_lower(s),
            LayoutPropValue::Keyword(k) => k.clone(),
            // EmitRef / Number / String can't be boolean predicates.
            _ => continue,
        };
        layers.push(state_layer(cond, state_style));
    }
    layers
}

/// Build a nested-ternary Dart expression for a colour that flips with
/// state. `layers` are tried in order; each contributes
/// `(cond) ? <value> :` when it carries the requested value. `base` is
/// the final fallback. The LAST layer is outermost and highest-precedence.
fn state_color_expr(
    layers: &[StateLayer],
    pick: impl Fn(&StateLayer) -> Option<&String>,
    base: &str,
) -> String {
    let mut acc = base.to_string();
    for layer in layers {
        if let Some(color) = pick(layer) {
            acc = format!(
                "_mosaicTruthy(( {} )) ? {} : {}",
                layer.cond.trim(),
                color,
                acc
            );
        }
    }
    acc
}

/// Everything `emit_styled_box` lowers from a part's OWN style props.
///
/// Split out of `emit_styled_box` without changing a byte of what it
/// emits. The point is the shape, not the saving: this is a function from
/// style props to a style, with no `LayoutNode`, no child, and no
/// `PipelineEmitError` -- so it can be CALLED, by a test or by a reporter,
/// without emitting a widget tree.
///
/// Flutter had no such seam. `emit_styled_box` takes a layout node, the
/// component name and the emit declarations and hands back generated Dart
/// TEXT, so the only way to ask "what did lowering do with `border-radius`?"
/// was to emit a whole subtree and read the answer back out of a string.
/// That is why Flutter is one of the two backends still reporting no style
/// degradations at all (#12022): there was nowhere to put the question.
///
/// Note what the caller keeps. The child is emitted by `emit_styled_box`
/// and appended as the last `args` entry, because building it needs the
/// layout and can fail. `inherited_text_style` is returned rather than
/// applied for the same reason -- it is threaded into the `TableCtx` the
/// child is emitted under (#15166), and the child is not this function's
/// business.
struct FlutterBoxStyle {
    /// `Container` arguments, in emission order, WITHOUT `child:`.
    args: Vec<String>,
    /// Fields of the `TextStyle(...)` in the `DefaultTextStyle.merge`
    /// wrapper the caller builds around the child.
    text_style_parts: Vec<String>,
    /// The already-joined text style a `HostInput` below this box inherits
    /// (#15166). A `TextField` does not read `DefaultTextStyle.merge`, so
    /// this is validated separately and threaded down instead.
    inherited_text_style: String,
}

/// Lower CSS `letter-spacing` from `em` into Flutter's absolute logical
/// pixels. Flutter's `TextStyle.letterSpacing` does not accept relative
/// units, so a non-zero value is only safe when this same part authors an
/// explicit pixel font size. Invalid or context-dependent values remain
/// unread and therefore show up in strict-profile degradation reports.
fn flutter_letter_spacing(props: &HashMap<String, String>) -> Option<f64> {
    let raw = props.get("letter-spacing")?.trim().trim_matches('"').trim();
    let em = if raw == "0" {
        0.0
    } else {
        raw.strip_suffix("em")?.trim().parse::<f64>().ok()?
    };
    if !em.is_finite() {
        return None;
    }

    let pixels = if em == 0.0 {
        0.0
    } else {
        let font_size = props
            .get("font-size")
            .and_then(|value| strict_pixel_length(value))?;
        em * font_size
    };
    if !pixels.is_finite() {
        return None;
    }

    record_style_read("letter-spacing");
    Some((pixels * 1_000_000.0).round() / 1_000_000.0)
}

fn flutter_text_transform_uppercase(props: &HashMap<String, String>) -> Option<bool> {
    let raw = props.get("text-transform")?.trim().trim_matches('"').trim();
    let uppercase = match raw {
        "uppercase" => true,
        "none" => false,
        _ => return None,
    };
    record_style_read("text-transform");
    Some(uppercase)
}

fn flutter_box_style(
    base: &HashMap<String, String>,
    layers: &[StateLayer],
    ctx: TableCtx,
) -> FlutterBoxStyle {
    // --- Sizing / alignment / padding args ---------------------------
    let mut args: Vec<String> = Vec::new();

    // width: a discovered column width (`columnWidths[c]`) wins; else an
    // explicit base `width`.
    if let (Some(slot), Some(idx)) = (ctx.column_widths_slot, ctx.cell_index) {
        args.push(format!("width: {slot}[{idx}]"));
    } else if let Some(w) = style_prop(base, "width").and_then(|w| fixed_pixel_length(w)) {
        // #15213 -- `fixed_pixel_length`, not `parse_pixel_value`. A
        // relative length here became `width: 0` and collapsed the subtree;
        // declining leaves the child to size itself, which is what every
        // one of these parts wants from `width: 100%` anyway.
        args.push(format!("width: {w}"));
    }
    if let Some(h) = style_prop(base, "height").and_then(|h| fixed_pixel_length(h)) {
        args.push(format!("height: {h}"));
    }
    if let Some(min_height) = style_prop(base, "min-height") {
        args.push(format!(
            "constraints: const BoxConstraints(minHeight: {})",
            parse_pixel_value(min_height)
        ));
    }
    if let Some(ta) = supported_text_align(base) {
        args.push(format!("alignment: {}", text_align_to_alignment(ta)));
    }
    let base_padding = style_prop(base, "padding").map(|v| parse_pixel_value(v));
    let padding_edges = flutter_padding_edges(base);
    let layered_padding = layers.iter().any(|layer| layer.padding.is_some());
    if padding_edges.is_some() || layered_padding {
        // Was `EdgeInsets.symmetric(horizontal: N)` on both arms, which is
        // wrong twice over (#15249): `symmetric` defaults the axis you omit
        // to ZERO, so every box authoring vertical padding rendered with
        // none -- and the guard looked only for the `padding` SHORTHAND, so
        // a part authoring nothing but longhands got no padding at all.
        //
        // The state-layer arm still resolves to one value, and now spreads
        // it with `all` rather than dropping the vertical axis. Only 12 of
        // the 1178 authored padding declarations in the repo sit inside a
        // state block, and none of them needs per-edge resolution.
        let arg = match &padding_edges {
            Some(edges) if !layered_padding => flutter_edge_insets(edges, true),
            _ => {
                let padding = state_color_expr(
                    layers,
                    |layer| layer.padding.as_ref(),
                    base_padding.as_deref().unwrap_or("0"),
                );
                format!("EdgeInsets.all({padding})")
            }
        };
        args.push(format!("padding: {arg}"));
    }

    // --- BoxDecoration: background (state-conditional) + border -------
    let base_bg = style_prop(base, "background")
        .or_else(|| style_prop(base, "background-color"))
        .and_then(|v| css_color_to_dart(v));
    let bg_expr = state_color_expr(
        layers,
        |l| l.background.as_ref(),
        base_bg.as_deref().unwrap_or("null"),
    );
    let deco_parts = flutter_decoration_parts(base, layers, Some(bg_expr), elevation_tier(base));
    args.push(format!(
        "decoration: BoxDecoration({})",
        deco_parts.join(", ")
    ));

    // --- Child, wrapped in a per-state text colour -------------------
    //
    // Text colour: the part's own base `color`, else the sheet's
    // inherited `color` (threaded via [`TableCtx`]), with the
    // per-state overrides folded on top. A `TextStyle` whose `color:`
    // is a runtime ternary can't be `const`.
    let base_text = style_prop(base, "color")
        .and_then(|v| css_color_to_dart(v))
        .or_else(|| ctx.sheet_text_color.map(str::to_string))
        .unwrap_or_else(|| "null".to_string());
    let text_color_expr = state_color_expr(layers, |l| l.text_color.as_ref(), &base_text);

    // Font family / size: the part's own, else the sheet's (the
    // VisiCalc monospace 12px lives on the `sheet` part, not the cell).
    let font_family = style_prop(base, "font-family")
        .map(String::as_str)
        .or(ctx.sheet_font_family);
    let font_size = style_prop(base, "font-size")
        .map(|v| parse_pixel_value(v))
        .or_else(|| ctx.sheet_font_size.map(str::to_string));
    let letter_spacing = flutter_letter_spacing(base);

    let mut text_style_parts: Vec<String> = vec![format!("color: {text_color_expr}")];
    if let Some(ff) = font_family {
        text_style_parts.push(format!("fontFamily: \"{}\"", escape_dart_string(ff)));
    }
    if let Some(fs) = font_size {
        text_style_parts.push(format!("fontSize: {fs}"));
    }
    if let Some(spacing) = letter_spacing {
        text_style_parts.push(format!("letterSpacing: {spacing}"));
    }

    // #15166 -- computed BEFORE the child is emitted, so it can be threaded
    // down. A Flutter `TextField` does not inherit the
    // `DefaultTextStyle.merge` written below it; an input authoring
    // `font: inherit` has no other way to follow the text around it.
    //
    // Built SEPARATELY from the merge copy, and validated the way
    // `host_input_text_style_arg` validates an input's own font. The merge
    // reads `font-size` through `parse_pixel_value`, whose contract is "0
    // on anything unreadable" -- harmless for a `Text`, which the theme
    // still sizes, but on a `TextField` `fontSize: 0` is an editor the user
    // cannot see or place a cursor in. That is the exact invariant
    // `inherit_is_dropped_rather_than_invented` pins for the explicit path,
    // and threading the merge copy verbatim would have walked around it.
    // An unregistered font family means nothing to Flutter, so the same
    // allow-list applies.
    let mut inherited_parts: Vec<String> = vec![format!("color: {text_color_expr}")];
    if let Some(family) = font_family.and_then(|f| match f.trim() {
        "monospace" => Some("\"monospace\""),
        "serif" => Some("\"serif\""),
        "sans-serif" => Some("\"sans-serif\""),
        _ => None,
    }) {
        inherited_parts.push(format!("fontFamily: {family}"));
    }
    if let Some(size) = style_prop(base, "font-size")
        .and_then(|v| strict_pixel_length(v))
        .or_else(|| ctx.sheet_font_size.and_then(strict_pixel_length))
    {
        inherited_parts.push(format!("fontSize: {size}"));
    }
    if let Some(spacing) = letter_spacing {
        inherited_parts.push(format!("letterSpacing: {spacing}"));
    }
    let inherited_text_style = inherited_parts.join(", ");

    FlutterBoxStyle {
        args,
        text_style_parts,
        inherited_text_style,
    }
}

/// Lower a styled `Box [part]` (a spreadsheet cell or header-cell) to a
/// fully-decorated Flutter `Container`. This is the Bug-B fix.
///
/// Produces (cell example):
///
/// ```dart
/// Container(
///   width: columnWidths[c],
///   height: 22,
///   alignment: Alignment.centerRight,
///   padding: const EdgeInsets.symmetric(horizontal: 2),
///   decoration: BoxDecoration(
///     color: (( r == selectedRow && c == selectedCol )) ? const Color(0xFF264F78)
///          : (( r == editRow && c == editCol )) ? const Color(0xFF1F4F3F)
///          : null,
///     border: Border.all(color: const Color(0xFF3F3F46), width: 1),
///   ),
///   child: DefaultTextStyle.merge(
///     style: TextStyle(color: (( r == … )) ? const Color(0xFFFFFFFF) : const Color(0xFFCCCCCC)),
///     child: <inner>,
///   ),
/// )
/// ```
///
/// A `Container` cannot take BOTH `color:` and `decoration:`, so the
/// background ALWAYS rides inside `BoxDecoration(color: …)` here. The
/// per-state text colour is applied with `DefaultTextStyle.merge` so it
/// reaches the child whether the child is a bare `Text` or an
/// `If`/`Else` ternary (Text vs editing TextField).
fn emit_styled_box(
    node: &LayoutNode,
    part: &str,
    indent: usize,
    part_styles: &HashMap<String, String>,
    component: &str,
    emits: &[EmitDecl],
    ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let ip = " ".repeat(indent + 2);

    let style_props = part_styles.get(part).map(String::as_str).unwrap_or("");
    let base = parse_style_props(style_props);
    let layers = collect_cell_state_layers(node, part, part_styles);

    let style = flutter_box_style(&base, &layers, ctx);
    let mut args = style.args;
    let text_style_parts = style.text_style_parts;
    let inherited_text_style = style.inherited_text_style;
    let ctx = TableCtx {
        inherited_text_style: Some(inherited_text_style.as_str()),
        ..ctx
    };
    let drag_gap = matches!(node.tag.as_str(), "HostDraggable" | "HostDropTarget")
        .then(|| style_prop(&base, "gap"))
        .flatten()
        .map(|value| parse_pixel_value(value));
    let expands_to_child_list = node.children.len() == 1 && node.children[0].tag == "For";
    let drag_body_uses_child_list = drag_body_lowers_to_child_list(node, part_styles);

    // The Box [cell] body is an `If (is-editing) { HostInput } Else
    // { Text }` pair — exactly one rendered widget after fusing. Detect
    // the leading `If` (+ optional `Else`) and emit the single ternary
    // directly, so the cell's `alignment:` actually positions the
    // content (a `Column` wrapper would expand to fill and defeat it).
    // Other shapes fall back to single-child / Column wrapping.
    let inner_child = if node.children.is_empty() {
        format!("{ip}const SizedBox.shrink()")
    } else if node.children[0].tag == "If" && !drag_body_uses_child_list {
        let else_node = node.children.get(1).filter(|n| n.tag == "Else");
        emit_if_dart(
            &node.children[0],
            else_node,
            indent + 4,
            part_styles,
            component,
            emits,
            ctx,
        )?
        .trim_end_matches('\n')
        .to_string()
    } else if node.children.len() == 1 && !(drag_gap.is_some() && expands_to_child_list) {
        emit_widget_tree(
            &node.children[0],
            indent + 4,
            part_styles,
            component,
            emits,
            ctx,
        )?
        .trim_end_matches('\n')
        .to_string()
    } else {
        let kids = emit_paired_children(
            &node.children,
            indent + 6,
            part_styles,
            component,
            emits,
            ctx,
        )?;
        if matches!(node.tag.as_str(), "HostDraggable" | "HostDropTarget") {
            if let Some(gap) = drag_gap {
                format!(
                    "{ip}Column(children: _mosaicWithGap(<Widget>[\n{kids}{ip}], {gap}, Axis.vertical))"
                )
            } else {
                format!("{ip}Column(children: [\n{kids}{ip}])")
            }
        } else {
            format!("{ip}Column(children: [\n{kids}{ip}])")
        }
    };
    let inner_child = inner_child.trim_start();

    let child_expr = format!(
        "DefaultTextStyle.merge(style: TextStyle({}), child: {inner_child})",
        text_style_parts.join(", ")
    );
    args.push(format!("child: {child_expr}"));

    // --- Assemble ----------------------------------------------------
    let mut out = String::new();
    out.push_str(&format!("{pad}Container(\n"));
    for a in &args {
        out.push_str(&format!("{ip}{a},\n"));
    }
    out.push_str(&format!("{pad})\n"));
    // Flutter rejects a `BoxDecoration` that combines a non-uniform
    // `Border(...)` with `borderRadius`. TaskApp's draggable cards use an
    // accented left edge, so keep that safe inner decoration and apply the
    // authored radius with an outer clip. The clip also matches the calendar
    // event's explicit overflow-hidden contract. Invalid or relative radii
    // remain unconsumed and therefore stay in the degradation report.
    if per_edge_border_expr(&base).is_some() {
        if let Some(radius) = flutter_border_radius(&base) {
            record_style_read("border-radius");
            let body = out.trim_end_matches('\n');
            out = format!(
                "{pad}ClipRRect(\n{ip}borderRadius: BorderRadius.circular({radius}),\n{ip}child: {},\n{pad})\n",
                body.trim_start()
            );
        }
    }
    Ok(out)
}

// =====================================================================
// Text + Image leaves
// =====================================================================

fn authored_font_size(node: &LayoutNode, part_styles: &HashMap<String, String>) -> Option<String> {
    let props = parse_style_props(part_styles.get(node.part_name.as_deref()?)?);
    props
        .get("font-size")
        .and_then(|s| strict_pixel_length(s))
        .inspect(|_| record_style_read("font-size"))
        .map(|s| s.to_string())
}

/// Lower the conservative CSS font-weight subset supported by Flutter.
///
/// The degradation recorder is updated only after a value successfully
/// lowers. Unsupported weights therefore remain visible instead of being
/// mistaken for native coverage merely because this code inspected them.
fn flutter_font_weight(props: &HashMap<String, String>) -> Option<&'static str> {
    let weight = match props.get("font-weight")?.trim() {
        "bold" | "700" => "FontWeight.w700",
        "600" => "FontWeight.w600",
        "500" => "FontWeight.w500",
        "normal" | "400" => "FontWeight.w400",
        _ => return None,
    };
    record_style_read("font-weight");
    Some(weight)
}

fn authored_font_weight(
    node: &LayoutNode,
    part_styles: &HashMap<String, String>,
) -> Option<&'static str> {
    let props = parse_style_props(part_styles.get(node.part_name.as_deref()?)?);
    flutter_font_weight(&props)
}

fn effective_font_size(
    node: &LayoutNode,
    part_styles: &HashMap<String, String>,
    ctx: TableCtx,
) -> Result<Option<String>, PipelineEmitError> {
    Ok(font_size_expression(node)?.or_else(|| {
        if authored_font_size(node, part_styles).is_some() {
            None
        } else {
            ctx.table_font_size.map(str::to_string)
        }
    }))
}

/// Unlike Text, TextField does not inherit DefaultTextStyle. Carry the same
/// table fallback to both leaves without replacing their own authored styles.
fn table_text_style(base: Option<String>, ctx: TableCtx) -> Option<String> {
    if ctx.table_font_size.is_none() {
        return base;
    }
    let mut fields = Vec::new();
    if let Some(size) = ctx.sheet_font_size.and_then(strict_pixel_length) {
        fields.push(format!("fontSize: {size}"));
    }
    if let Some(family) = ctx.sheet_font_family {
        fields.push(format!("fontFamily: \"{}\"", escape_dart_string(family)));
    }
    if let Some(color) = ctx.sheet_text_color {
        fields.push(format!("color: {color}"));
    }
    let fallback = format!("TextStyle({})", fields.join(", "));
    let fallback = match ctx.inherited_text_style {
        Some(style) => format!("{fallback}.merge(TextStyle({style}))"),
        None => fallback,
    };
    Some(match base {
        Some(base) => format!("{fallback}.merge({base})"),
        None => fallback,
    })
}

/// UI36 numeric typography. Unsupported placements remain visible in the
/// artifact report; supported text controls reject invalid authored values.
fn font_size_expression(node: &LayoutNode) -> Result<Option<String>, PipelineEmitError> {
    let Some(value) = find_prop_value(node, "font-size") else {
        return Ok(None);
    };
    match value {
        LayoutPropValue::Number(n) if n.is_finite() && *n > 0.0 => {
            Ok(Some(dart_double_literal(*n)))
        }
        LayoutPropValue::SlotRef(name) => {
            let field = to_camel_case_first_lower(name);
            validate_slot_or_field_name(&field)?;
            Ok(Some(format!("_mosaicFontSize(this.{field})")))
        }
        _ => Err(PipelineEmitError::InvalidFontSize(
            "expected a positive finite number or numeric component slot".into(),
        )),
    }
}

/// Whether a font-size binding has an implemented Flutter projection.
pub fn has_native_font_size(node: &LayoutNode) -> bool {
    matches!(
        node.tag.as_str(),
        "Text" | "HostButton" | "HostInput" | "Input" | "HostTable"
    ) && matches!(font_size_expression(node), Ok(Some(_)))
}

fn validate_font_sizes(node: &LayoutNode, slots: &[SlotDecl]) -> Result<(), PipelineEmitError> {
    if matches!(
        node.tag.as_str(),
        "Text" | "HostButton" | "HostInput" | "Input" | "HostTable"
    ) {
        font_size_expression(node)?;
        if let Some(LayoutPropValue::SlotRef(name)) = find_prop_value(node, "font-size") {
            if !slots
                .iter()
                .any(|slot| slot.name == *name && slot.r#type == SlotType::Number)
            {
                return Err(PipelineEmitError::InvalidFontSize(format!(
                    "{name} is not a numeric component slot"
                )));
            }
        }
    }
    for child in &node.children {
        validate_font_sizes(child, slots)?;
    }
    Ok(())
}

/// Lower a `Text` node to a `Text("...")` widget. Accepts the
/// `content` prop as a string literal, slot ref, or (UI28-1 / U29-D1)
/// an Expr that evaluates in the surrounding closure scope. Expr
/// passes verbatim into `Text(...)` so For-loop bindings like
/// `Text ( content: ( v ) )` reach the Flutter widget unchanged.
/// A bare NAME (`Text ( content: row )`) reads the variable it names,
/// a For binding or the component's own slot, as `row.toString()`.
fn emit_text(
    node: &LayoutNode,
    indent: usize,
    part_styles: &HashMap<String, String>,
    ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let text_props = node
        .part_name
        .as_deref()
        .and_then(|part| part_styles.get(part))
        .map(String::as_str)
        .map(parse_style_props)
        .unwrap_or_default();
    let uppercase = flutter_text_transform_uppercase(&text_props).unwrap_or(false);
    let (value, is_const) = if let Some(s) = find_string_prop(node, "content") {
        (format!("\"{}\"", escape_dart_string(s)), false)
    } else if let Some(slot) = find_slot_ref_prop(node, "content") {
        let camel = to_camel_case_first_lower(slot);
        (camel, false)
    } else if let Some(name) = find_keyword_prop(node, "content") {
        // A bare NAME is a variable, not a string (UI29 §3.3
        // `name_ref ::= NAME`). In
        //
        //     For ( each: slot: rows, as: row ) { Text ( content: row ) }
        //
        // each label must show that row's value, as React (`{row}`),
        // HTML (`{{row}}`) and XAML (`{x:Bind Row}`) do. This arm used to
        // fall through to `const Text("")`, and because the loop's
        // parameter is chosen by scanning the emitted body for the binding
        // (`dart_source_references_identifier`), the blank body also made
        // the loop discard it: `rows.map((_) => const Text(""))`. Naming
        // the binding here is what makes the loop bind `(row)` again, and
        // an `index:` binding `final i = entry.key;`.
        //
        // Dart's own scoping gives UI29 §3.4's "For wins": the closure
        // parameter shadows a widget field of the same name, and outside
        // any loop the NAME reads the component's own slot field, as
        // React's destructured prop does. A NAME bound by neither fails
        // `dart analyze` with "Undefined name", as React fails `tsc`.
        //
        // `Text` takes a `String`, and a bound value need not be one: an
        // `index:` binding is an `int` and a `list<number>` element a
        // `double`. `.toString()` renders any of them, as
        // `drag_text_prop_expression` already does for a bare NAME. The
        // result is never a constant, so the widget is never `const`:
        //
        //   authored                 emitted
        //   ------------------------ ------------------------------
        //   content: row             Text(row.toString())
        //   content: row-item        Text(rowItem.toString())
        //   content: i   (index:)    Text(i.toString())          "0"
        //   content: display-name    Text(displayName.toString())
        let binding = to_camel_case_first_lower(name);
        validate_slot_or_field_name(&binding)?;
        (format!("{binding}.toString()"), false)
    } else if let Some(expr_text) = node
        .props
        .iter()
        .find(|p| p.name == "content")
        .and_then(|p| match &p.value {
            LayoutPropValue::Expr(t) => Some(t.as_str()),
            _ => None,
        })
    {
        // UI28-1 / U29-D1 — Expr content passes verbatim into Text so
        // surrounding For-loop bindings remain live.
        (expr_text.to_string(), false)
    } else {
        ("\"\"".to_string(), true)
    };
    let value = if uppercase {
        format!("({value}).toUpperCase()")
    } else {
        value
    };
    let text = format!(
        "{}Text({value})",
        if is_const && !uppercase { "const " } else { "" }
    );

    let size = effective_font_size(node, part_styles, ctx)?;
    let base = table_text_style(host_input_text_style_arg(node, part_styles), ctx);
    let text = if size.is_some() || base.is_some() {
        let base = base.unwrap_or_else(|| "const TextStyle()".into());
        let style = size
            .map(|size| format!("({base}).copyWith(fontSize: {size})"))
            .unwrap_or(base);
        format!(
            "{}, style: {style})",
            text.trim_start_matches("const ").strip_suffix(')').unwrap()
        )
    } else {
        text
    };
    let text = if let Some(alignment) = supported_text_align(&text_props) {
        format!(
            "{}, textAlign: {})",
            text.strip_suffix(')').unwrap(),
            text_align_to_text_align(alignment)
        )
    } else {
        text
    };

    // A Flutter `Text` has no padding argument. Preserve CSS-shaped padding
    // by wrapping the visual widget, using the same per-edge resolver as
    // containers and host buttons. Keeping this before the accessibility
    // wrappers means Semantics/ExcludeSemantics still describe the entire
    // padded visual node rather than only its glyph child (#16241).
    let text = match flutter_padding_edges(&text_props) {
        Some(edges) => {
            let insets = flutter_edge_insets(&edges, false);
            if let Some(child) = text.strip_prefix("const ") {
                format!("const Padding(padding: {insets}, child: {child})")
            } else {
                format!("Padding(padding: const {insets}, child: {text})")
            }
        }
        None => text,
    };
    // Text has no paint or shape arguments of its own. Rounded TaskApp chips
    // and calendar day numbers therefore need one surface wrapper shared by
    // their background and radius. Reading either declaration only after it
    // becomes a concrete BoxDecoration keeps unsafe values visible to the
    // degradation reporter.
    let text = if let Some(radius) = flutter_border_radius(&text_props) {
        record_style_read("border-radius");
        let background = text_props
            .get("background")
            .and_then(|value| css_color_to_dart(value))
            .map(|color| ("background", color))
            .or_else(|| {
                text_props
                    .get("background-color")
                    .and_then(|value| css_color_to_dart(value))
                    .map(|color| ("background-color", color))
            });
        let mut decoration = Vec::new();
        if let Some((name, color)) = background {
            record_style_read(name);
            decoration.push(format!("color: {color}"));
        }
        decoration.push(format!("borderRadius: BorderRadius.circular({radius})"));
        format!(
            "Container(decoration: BoxDecoration({}), child: {text})",
            decoration.join(", ")
        )
    } else {
        text
    };
    let hidden = matches!(find_prop_value(node, "a11y-role"), Some(LayoutPropValue::Keyword(value)) if value == "none")
        || matches!(find_prop_value(node, "a11y-hidden"), Some(LayoutPropValue::Keyword(value)) if value == "true");
    if hidden {
        return Ok(format!("{pad}ExcludeSemantics(child: {text})\n"));
    }

    let label = match find_prop_value(node, "a11y-label") {
        Some(LayoutPropValue::String(value)) => Some(format!("\"{}\"", escape_dart_string(value))),
        Some(LayoutPropValue::SlotRef(slot)) => Some(to_camel_case_first_lower(slot)),
        _ => None,
    };
    let heading = matches!(find_prop_value(node, "a11y-role"), Some(LayoutPropValue::Keyword(value)) if value == "heading");
    if label.is_none() && !heading {
        return Ok(format!("{pad}{text}\n"));
    }
    let mut args = Vec::new();
    if let Some(label) = label {
        args.push(format!("label: {label}"));
        args.push("excludeSemantics: true".to_string());
    }
    if heading {
        args.push("header: true".to_string());
    }
    args.push(format!("child: {text}"));
    Ok(format!("{pad}Semantics({})\n", args.join(", ")))
}

/// Lower an `Image` node to `Image.network(...)` for URL sources or
/// `Image.asset(...)` for bundled assets. Heuristic: anything that
/// starts with `http://` or `https://` is a network image; everything
/// else is treated as an asset path.
fn emit_image(node: &LayoutNode, indent: usize) -> String {
    let pad = " ".repeat(indent);
    let source = find_string_prop(node, "source").unwrap_or("");
    let is_url = source.starts_with("http://") || source.starts_with("https://");
    let factory = if is_url { "network" } else { "asset" };
    format!("{pad}Image.{factory}(\"{}\")\n", escape_dart_string(source))
}

// =====================================================================
// UI29 host primitives
// =====================================================================

/// An input owns its controller for the lifetime of its mounted widget. Parent
/// rebuilds synchronize changed text without replacing selection/composition.
const INPUT_CONTROLLER_HELPER: &str = r#"
class _MosaicInputController extends StatefulWidget {
  final String value;
  final Widget Function(TextEditingController) builder;
  const _MosaicInputController({required this.value, required this.builder});

  @override
  State<_MosaicInputController> createState() => _MosaicInputControllerState();
}

class _MosaicInputControllerState extends State<_MosaicInputController> {
  late final TextEditingController _controller;

  @override
  void initState() {
    super.initState();
    _controller = TextEditingController(text: widget.value);
  }

  @override
  void didUpdateWidget(covariant _MosaicInputController oldWidget) {
    super.didUpdateWidget(oldWidget);
    // A presentation-only rebuild must not overwrite a local edit. An echoed
    // onChange value must not clear the IME's active composing range either.
    if (widget.value != oldWidget.value && widget.value != _controller.text) {
      final selection = _controller.selection;
      final length = widget.value.length;
      _controller.value = TextEditingValue(
        text: widget.value,
        selection: selection.isValid
            ? selection.copyWith(
                baseOffset: selection.baseOffset.clamp(0, length),
                extentOffset: selection.extentOffset.clamp(0, length),
              )
            : TextSelection.collapsed(offset: length),
      );
    }
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.builder(_controller);
}
"#;

/// UI25 §4 — the keys that commit a multi-line text field: Ctrl+Enter
/// (Windows, Linux) and Cmd+Enter (macOS), on the main and keypad Enter.
/// Binding both modifiers on every platform is what the other backends do
/// (`ctrlKey || metaKey`); neither chord means anything else in a TextField.
const COMMIT_CHORDS_HELPER: &str = r#"
Map<ShortcutActivator, VoidCallback> _mosaicCommitChords(VoidCallback commit) =>
    <ShortcutActivator, VoidCallback>{
      const SingleActivator(LogicalKeyboardKey.enter, control: true): commit,
      const SingleActivator(LogicalKeyboardKey.enter, meta: true): commit,
      const SingleActivator(LogicalKeyboardKey.numpadEnter, control: true): commit,
      const SingleActivator(LogicalKeyboardKey.numpadEnter, meta: true): commit,
    };
"#;

/// Does any text field commit from a text area (UI25 §4)? Gates the
/// `_mosaicCommitChords` helper and the services import it needs.
fn layout_has_multiline_commit(node: &LayoutNode) -> bool {
    (matches!(node.tag.as_str(), "HostInput" | "Input")
        && find_keyword_prop(node, "multiline") == Some("true")
        && find_emit_ref_prop(node, "onCommit").is_some())
        || node.children.iter().any(layout_has_multiline_commit)
}

/// Lower both Input spellings through the shared stateful controller owner.
fn emit_host_input(
    node: &LayoutNode,
    indent: usize,
    part_styles: &HashMap<String, String>,
    component: &str,
    emits: &[EmitDecl],
    ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    // A direct Row child normally expands so a text field receives bounded
    // constraints. A fixed authored width is already a real bound and must win
    // over that fallback; the shared leaf wrapper above applies the SizedBox.
    let fixed_width = part_fixed_width(node, part_styles);
    let direct_row_child =
        ctx.direct_row_child && fixed_width.is_none() && !ctx.fill_width_owned_by_parent;
    let pad = " ".repeat(indent);
    let field_pad = if direct_row_child {
        " ".repeat(indent + 2)
    } else {
        pad.clone()
    };
    let accessibility_label = match find_prop_value(node, "a11y-label") {
        Some(LayoutPropValue::String(label)) => Some(format!("\"{}\"", escape_dart_string(label))),
        Some(LayoutPropValue::SlotRef(slot)) => {
            let field = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&field)?;
            Some(field)
        }
        Some(LayoutPropValue::Expr(expr)) => Some(expr.clone()),
        _ => None,
    };
    let input_pad = if accessibility_label.is_some() {
        format!("{field_pad}  ")
    } else {
        field_pad.clone()
    };
    // UI28-1 / U29-D1 — accept Expr in `value:` so
    // mosaic-pkg-grid v0.2.0's `HostInput ( value: ( v ) )` shape
    // reaches the TextField with the For-bound cell text. The Expr
    // is the literal Dart expression evaluated in the surrounding
    // closure's scope; verbatim pass-through matches Text content.
    let value_expr: String = if let Some(slot) = find_slot_ref_prop(node, "value") {
        let camel = to_camel_case_first_lower(slot);
        validate_slot_or_field_name(&camel)?;
        camel
    } else if let Some(s) = find_string_prop(node, "value") {
        format!("\"{}\"", escape_dart_string(s))
    } else if let Some(expr_text) =
        node.props
            .iter()
            .find(|p| p.name == "value")
            .and_then(|p| match &p.value {
                LayoutPropValue::Expr(t) => Some(t.clone()),
                _ => None,
            })
    {
        expr_text
    } else {
        "\"\"".to_string()
    };

    let mut out = String::new();
    if direct_row_child {
        writeln!(out, "{pad}Expanded(").unwrap();
        if let Some(label) = &accessibility_label {
            writeln!(out, "{field_pad}child: Semantics(").unwrap();
            writeln!(out, "{field_pad}  label: {label},").unwrap();
            writeln!(out, "{field_pad}  textField: true,").unwrap();
            writeln!(out, "{field_pad}  child: _MosaicInputController(").unwrap();
        } else {
            writeln!(out, "{field_pad}child: _MosaicInputController(").unwrap();
        }
    } else if let Some(label) = &accessibility_label {
        writeln!(out, "{field_pad}Semantics(").unwrap();
        writeln!(out, "{field_pad}  label: {label},").unwrap();
        writeln!(out, "{field_pad}  textField: true,").unwrap();
        writeln!(out, "{field_pad}  child: _MosaicInputController(").unwrap();
    } else {
        writeln!(out, "{field_pad}_MosaicInputController(").unwrap();
    }
    // UI25 §4 — a text area commits on Ctrl+Enter, or Cmd+Enter on macOS,
    // from a hardware keyboard: `TextInputAction.newline` never submits, so
    // `onSubmitted` cannot carry it. The TextField is wrapped in
    // `CallbackShortcuts`, which sees the chord as the key event travels up
    // the focus tree from the field. A key event the framework handles is
    // not delivered to the platform text input, so the chord inserts no
    // newline; bare Enter is not bound and still breaks the line.
    //
    //   field       | builder returns                         | commit fires on
    //   ------------+-----------------------------------------+-----------------
    //   single-line | TextField(onSubmitted: ...)             | Enter
    //   multiline   | CallbackShortcuts(child: TextField(...)) | Ctrl/Cmd+Enter
    //
    // The payload reads the controller's live text: it is the field's
    // current value, exactly what `onSubmitted` hands a single-line commit.
    let multiline = find_keyword_prop(node, "multiline") == Some("true");
    let multiline_commit = match find_emit_ref_prop(node, "onCommit").filter(|_| multiline) {
        Some(emit_name) => {
            let case = pascalize(&strip_on_prefix(emit_name));
            validate_emit_name(&case)?;
            let args = host_input_event_args(emits, emit_name, "mosaicController.text")?;
            Some(format!("dispatch({component}Event{case}({args}))"))
        }
        None => None,
    };
    writeln!(out, "{input_pad}  value: {value_expr},").unwrap();
    // The TextField sits one level deeper inside the shortcut wrapper.
    let input_pad = if let Some(commit) = &multiline_commit {
        writeln!(
            out,
            "{input_pad}  builder: (mosaicController) => CallbackShortcuts(\n{input_pad}    bindings: _mosaicCommitChords(() => {commit}),\n{input_pad}    child: TextField("
        )
        .unwrap();
        format!("{input_pad}  ")
    } else {
        writeln!(out, "{input_pad}  builder: (mosaicController) => TextField(").unwrap();
        input_pad
    };
    writeln!(out, "{input_pad}    controller: mosaicController,").unwrap();

    // #15142 -- ONE decoration writer. The hint used to be emitted here on
    // its own and the part style was dropped entirely; both now funnel
    // through `host_input_decoration_arg`, because `decoration:` is a named
    // argument and a second one is a Dart compile error.
    let hint = host_input_hint_expr(node)?;
    if let Some(decoration) = host_input_decoration_arg(node, part_styles, hint.as_deref()) {
        writeln!(
            out,
            "{input_pad}  decoration: InputDecoration({decoration}),"
        )
        .unwrap();
    }
    // TextField does not read DefaultTextStyle; preserve the existing explicit
    // inheritance path before overriding only the numeric size.
    let text_style = host_input_text_style_arg(node, part_styles).or_else(|| {
        inherits_enclosing_font(node, part_styles)
            .then_some(ctx.inherited_text_style)
            .flatten()
            .map(|inherited| format!("TextStyle({inherited})"))
    });
    let text_style = table_text_style(text_style, ctx);
    if let Some(size) = effective_font_size(node, part_styles, ctx)? {
        let base = text_style.unwrap_or_else(|| "const TextStyle()".into());
        writeln!(
            out,
            "{input_pad}  style: ({base}).copyWith(fontSize: {size}),"
        )
        .unwrap();
    } else if let Some(text_style) = text_style {
        writeln!(out, "{input_pad}  style: {text_style},").unwrap();
    }

    if let Some(read_only) = bool_prop_expression(node, "read-only")? {
        writeln!(out, "{input_pad}  readOnly: {read_only},").unwrap();
    }
    // UI58 — `disabled` is a DIFFERENT affordance from `read-only` above: a
    // read-only field takes keyboard focus, is selectable, and announces as
    // editable-but-read-only; a disabled one is skipped by focus and
    // announces as unavailable. The toolkit forwarded its `disabled` slot to
    // `read-only` because this did not exist (#14772).
    //
    // Flutter spells it `enabled`, so the bound expression is negated.
    if let Some(disabled) = bool_prop_expression(node, "disabled")? {
        writeln!(out, "{input_pad}  enabled: !({disabled}),").unwrap();
    }
    if find_keyword_prop(node, "auto-focus") == Some("true") {
        writeln!(out, "{input_pad}  autofocus: true,").unwrap();
    }
    // UI25 `multiline: true` — the field grows with its text and Enter
    // inserts a newline. Flutter never read this prop, so `Input [ … ] (
    // multiline: true )` — Trestle's note body, the note-type editor's
    // templates — rendered as a single-line TextField on Flutter while
    // every other native backend drew a text area (J3b-pre, #14416).
    // `minLines: 8` matches Compose's `BasicTextField(minLines = 8)`;
    // `maxLines: null` removes the one-line cap.
    if find_keyword_prop(node, "multiline") == Some("true") {
        writeln!(out, "{input_pad}  keyboardType: TextInputType.multiline,").unwrap();
        writeln!(
            out,
            "{input_pad}  textInputAction: TextInputAction.newline,"
        )
        .unwrap();
        writeln!(out, "{input_pad}  minLines: 8,").unwrap();
        writeln!(out, "{input_pad}  maxLines: null,").unwrap();
    }

    // onChange — wraps the new value in a dispatched event.
    //
    // The dispatched event subclass is named `<Component>Event<Case>`
    // — matching the sealed-class hierarchy `emit_widget_class`
    // generates at the top of the file (see also the
    // `dispatch: void Function(<Component>Event)` field).  Both
    // pieces — the component name and the case — are in scope here,
    // so we produce a real call.  v0.1.0 of the emitter wrote a
    // literal `/* TODO: ... */` placeholder in the dispatch argument
    // position, which broke compilation of every generated widget
    // that wired an onChange handler.
    //
    // Single named field `value: String` matches the .mil
    // declaration `emit on<Case> ( value : text )` used by VisiCalc's
    // FormulaBar.  Components whose `onChange` carries a different
    // payload shape will need to extend this codegen — for now any
    // alternate shape would produce a Dart compile error rather than
    // a silent TODO that ships at runtime.
    if let Some(emit_name) = find_emit_ref_prop(node, "onChange") {
        let case = pascalize(&strip_on_prefix(emit_name));
        validate_emit_name(&case)?;
        let args = host_input_event_args(emits, emit_name, "value")?;
        writeln!(
            out,
            "{input_pad}  onChanged: (value) => dispatch({component}Event{case}({args})),"
        )
        .unwrap();
    }
    // `TextInputAction.newline` never submits, so a multiline field's
    // `onSubmitted` would be dead code: Enter is a line break there, on every
    // backend (#15930). Its commit is the shortcut wrapper's instead.
    if let Some(emit_name) = find_emit_ref_prop(node, "onCommit").filter(|_| !multiline) {
        let case = pascalize(&strip_on_prefix(emit_name));
        validate_emit_name(&case)?;
        let args = host_input_event_args(emits, emit_name, "value")?;
        writeln!(
            out,
            "{input_pad}  onSubmitted: (value) => dispatch({component}Event{case}({args})),"
        )
        .unwrap();
    }
    writeln!(out, "{input_pad}  ),").unwrap();
    // Close the shortcut wrapper and restore the controller's indent.
    let input_pad = if multiline_commit.is_some() {
        let outer = input_pad[..input_pad.len() - 2].to_string();
        writeln!(out, "{outer}  ),").unwrap();
        outer
    } else {
        input_pad
    };
    writeln!(out, "{input_pad})").unwrap();
    if accessibility_label.is_some() {
        writeln!(out, "{field_pad})").unwrap();
    }
    if direct_row_child {
        writeln!(out, "{pad})").unwrap();
    }
    Ok(out)
}

/// A length that is safe to format directly into generated Dart, or `None`.
///
/// Deliberately stricter than [`parse_pixel_value`], whose "0 on anything
/// unreadable" fallback is right where it is used and wrong here. Three
/// separate ways an authored length breaks the generated app:
///
///  - **Unreadable.** `inherit`, `90%`, `0.9rem`, `large`. Falling back to
///    `0` would compile and then render a zero-width border or zero-size
///    text -- silently invisible. Dropping instead leaves the framework
///    default, which is the honest answer.
///  - **Negative.** `BorderSide`'s constructor is `assert(width >= 0.0)`,
///    so a negative width type-checks and then THROWS when the widget
///    builds, taking out its whole subtree. `per_edge_border_expr` guards
///    this the same way.
///  - **Absurd.** Rust's `Display` for f64 never uses exponent notation, so
///    a finite `1e300` expands to a 301-digit bare literal that Dart
///    rejects outright (`integer_literal_imprecise_as_double`) -- one
///    authored value stopping the whole app from compiling.
///
/// `-0px` still reads as zero (IEEE `-0.0 >= 0.0`), so a part zeroing a
/// border that way keeps mapping to `InputBorder.none`.
fn strict_pixel_length(s: &str) -> Option<f64> {
    const MAX_EXACT_INT: f64 = 9_007_199_254_740_992.0; // 2^53
    let t = s.trim();
    let t = t.strip_suffix("px").unwrap_or(t);
    t.parse::<f64>()
        .ok()
        .filter(|f| f.is_finite() && *f >= 0.0 && f.abs() <= MAX_EXACT_INT)
        // IEEE `-0.0 >= 0.0` is true, and callers format with `{}`, which
        // prints `-0`. Harmless to Dart (it reads as `-0.0`, satisfying
        // `assert(width >= 0.0)`) but it puts a `width: -` into generated
        // source from a legal input, which is the invariant the tests
        // assert. Same normalisation as `parse_pixel_value`.
        .map(|f| if f == 0.0 { 0.0 } else { f })
}

/// Return a representable fixed corner radius without claiming support yet.
///
/// Callers record `border-radius` only after attaching the value to a real
/// Flutter shape or clipping widget. This keeps percentages, negative values,
/// and radius-only paths that cannot express a shape visible to the style-debt
/// reporter instead of treating inspection as lowering.
fn flutter_border_radius(props: &HashMap<String, String>) -> Option<f64> {
    props
        .get("border-radius")
        .and_then(|value| strict_pixel_length(value))
}

/// Did this part ask to inherit the surrounding font? (#15166)
///
/// Only an explicit `inherit` counts. CSS does NOT give a text input the
/// surrounding font by default -- which is exactly why `font: inherit` is a
/// standard reset -- so applying the enclosing style to every unstyled input
/// would diverge from the web backends rather than agree with them.
fn inherits_enclosing_font(node: &LayoutNode, part_styles: &HashMap<String, String>) -> bool {
    let Some(part) = node.part_name.as_deref() else {
        return false;
    };
    let Some(style) = part_styles.get(part) else {
        return false;
    };
    let parsed = parse_style_props(style);
    parsed.iter().any(|(name, value)| {
        let is_font = name == "font" || name.starts_with("font-");
        if is_font {
            record_style_read(name);
        }
        is_font && value.trim().eq_ignore_ascii_case("inherit")
    })
}

/// A text field's `placeholder` as the Dart expression `hintText:` takes,
/// for `HostInput`, the legacy `Input` and `HostNumberInput` alike.
///
/// | authored form          | `hintText:`                          |
/// |------------------------|--------------------------------------|
/// | `placeholder : "Text"` | `"Text"` (escaped)                   |
/// | `placeholder : 3`      | `"3"`                                |
/// | `placeholder : slot: s`| `s` (camelCased, validated)          |
/// | `placeholder : item`   | `item` (a `For` binding, validated)  |
/// | `placeholder : ( e )`  | `( e )`, verbatim like `a11y-label`  |
///
/// This read string literals only, so every slot-bound placeholder (each
/// toolkit `Input`, the note-type editor's card templates) showed no hint,
/// and nothing reported the drop.
fn host_input_hint_expr(node: &LayoutNode) -> Result<Option<String>, PipelineEmitError> {
    Ok(match find_prop_value(node, "placeholder") {
        Some(LayoutPropValue::String(text)) => Some(format!("\"{}\"", escape_dart_string(text))),
        Some(LayoutPropValue::Number(number)) => Some(format!("\"{number}\"")),
        Some(LayoutPropValue::SlotRef(name)) | Some(LayoutPropValue::Keyword(name)) => {
            let field = to_camel_case_first_lower(name);
            validate_slot_or_field_name(&field)?;
            Some(field)
        }
        Some(LayoutPropValue::Expr(expr)) if !expr.trim().is_empty() => Some(expr.clone()),
        _ => None,
    })
}

/// #15142 -- lower a `HostInput`'s part style into its `InputDecoration`.
///
/// Until this existed `emit_host_input` took `_part_styles` and never read
/// it, so NO authored style reached a text input on Flutter. That is not a
/// cosmetic gap: a bare `TextField` keeps Material's default decoration --
/// an underline border and a generous `contentPadding` -- so an input is
/// materially taller than the text it replaces. In a grid that makes the
/// editing row taller than its display rows, which is #15048.
///
/// Returns the ARGUMENTS for a single `InputDecoration(..)`, hint included,
/// or `None` when there is nothing to say. `hint` is already a Dart
/// expression (see [`host_input_hint_expr`]): a quoted literal or a bound
/// value. It must stay the only producer
/// of that argument: `decoration:` is a named parameter, and emitting it
/// twice is a Dart compile error. The same shape bit the Qt emitter, which
/// writes `color` from two places onto one `TextInput` (#15155).
///
/// What is lowered, and what is deliberately not:
///
/// | authored          | Dart                                        |
/// | ----------------- | ------------------------------------------- |
/// | `padding`         | `isDense: true, contentPadding: EdgeInsets`  |
/// | `border: 0 / none`| `border: InputBorder.none`                   |
/// | `border: W solid C` | `OutlineInputBorder(borderSide: ..)`       |
/// | `border-radius`   | `OutlineInputBorder(borderRadius: ..)`       |
/// | `background`      | `filled: true, fillColor: ..`                |
///
/// Text colour and font are NOT lowered here. They belong on `TextField`'s
/// `style:`, not its decoration, and how a `TextField` resolves its own
/// style against an enclosing `DefaultTextStyle` needs its own measurement
/// before anything is emitted -- authoring a colour blind is precisely what
/// broke Compose (`Color.Transparent`) and Qt (duplicate property) on
/// #15048. Tracked separately rather than guessed at.
///
/// Anything unrecognised is dropped and remains visible in the emitter's
/// style-degradation report (#12022). Dropping is correct-by-omission:
/// `css_color_to_dart` returns `None` for `inherit` and `transparent`
/// rather than inventing a brush, and invalid or context-dependent radii
/// stay unconsumed rather than being misreported as supported.
fn host_input_decoration_arg(
    node: &LayoutNode,
    part_styles: &HashMap<String, String>,
    hint: Option<&str>,
) -> Option<String> {
    let props = node
        .part_name
        .as_deref()
        .and_then(|part| part_styles.get(part))
        .map(String::as_str)
        .map(parse_style_props)
        .unwrap_or_default();

    let mut args: Vec<String> = Vec::new();
    if let Some(hint) = hint {
        args.push(format!("hintText: {hint}"));
    }

    // `isDense` matters as much as the padding itself: without it Material
    // enforces a 48dp minimum touch target that no `contentPadding` can
    // undercut, so a `padding: 0px` alone still leaves the row taller.
    if let Some(padding) = style_prop(&props, "padding") {
        args.push("isDense: true".to_string());
        args.push(format!(
            "contentPadding: EdgeInsets.all({})",
            parse_pixel_value(padding)
        ));
    }

    if let Some(border) = host_input_border_expr(&props) {
        args.push(format!("border: {border}"));
    }

    if let Some(fill) = style_prop(&props, "background")
        .or_else(|| style_prop(&props, "background-color"))
        .and_then(|v| css_color_to_dart(v))
    {
        args.push("filled: true".to_string());
        args.push(format!("fillColor: {fill}"));
    }

    (!args.is_empty()).then(|| args.join(", "))
}

/// The `border:` argument for a `HostInput`'s decoration, or `None` when the
/// part authors no border at all (leaving Material's default underline,
/// which is what every input rendered before #15142).
///
/// A zero or `none` border is the interesting case -- it is how a part says
/// "this input must not add a box" -- and it must map to `InputBorder.none`
/// rather than to a zero-width `OutlineInputBorder`, which still reserves
/// space and still paints a hairline.
fn host_input_border_expr(props: &HashMap<String, String>) -> Option<String> {
    // A STRICT length parse, deliberately not `parse_pixel_value`. That
    // helper falls back to "0" for anything it cannot read, which is right
    // where it is used but catastrophic here: the shorthand
    // `border: 1px solid #32463b` is unparseable as a single length, would
    // fall back to 0, and would therefore be classified as "no border" --
    // silently DELETING the border from every input that authors one.
    // VisiCalc's formula bar caught this; it lost its outline the first
    // time this function was written.
    fn is_zero(v: &str) -> bool {
        let t = v.trim();
        t == "none" || strict_pixel_length(t) == Some(0.0)
    }

    let shorthand = style_prop(props, "border").map(|s| s.trim().to_string());
    let width = style_prop(props, "border-width").map(|s| s.trim().to_string());
    let style = style_prop(props, "border-style").map(|s| s.trim().to_string());

    if style.as_deref() == Some("none")
        || width.as_deref().is_some_and(is_zero)
        || shorthand.as_deref().is_some_and(is_zero)
    {
        if let Some(radius) = flutter_border_radius(props) {
            record_style_read("border-radius");
            return Some(format!(
                "OutlineInputBorder(borderSide: BorderSide.none, borderRadius: BorderRadius.circular({radius}))"
            ));
        }
        return Some("InputBorder.none".to_string());
    }

    // `<width> solid <colour>`, the only multi-token form authored in this
    // repo. A shorthand naming a style this emitter cannot draw is left to
    // Material's default rather than approximated -- `dashed` silently
    // becoming `solid` would be a worse lie than deliberately declining it.
    let (side_width, side_color) = match shorthand.as_deref() {
        Some(text) => {
            if !text.split_whitespace().any(|t| t == "solid") {
                return None;
            }
            let w = text.split_whitespace().find_map(strict_pixel_length);
            let c = text.split_whitespace().find_map(css_color_to_dart);
            (w, c)
        }
        None => (
            width.as_deref().and_then(strict_pixel_length),
            style_prop(props, "border-color").and_then(|v| css_color_to_dart(v)),
        ),
    };
    let side_width = side_width?;
    let mut side: Vec<String> = Vec::new();
    if let Some(color) = side_color {
        side.push(format!("color: {color}"));
    }
    side.push(format!("width: {side_width}"));
    let mut outline = vec![format!("borderSide: BorderSide({})", side.join(", "))];

    // Read the property through the recorder only after proving that this
    // widget occurrence has an outline and that the value is representable.
    // A direct `style_prop` read before either check would make radius-only
    // and percentage declarations disappear from #12022's report even though
    // no Dart consumed them.
    if let Some(radius) = flutter_border_radius(props) {
        record_style_read("border-radius");
        outline.push(format!("borderRadius: BorderRadius.circular({radius})"));
    }

    Some(format!("OutlineInputBorder({})", outline.join(", ")))
}

/// #15142 -- lower a `HostInput`'s text properties onto `TextField`'s
/// `style:`, which is a DIFFERENT argument from its decoration.
///
/// This is not optional polish, it is most of the height fix. A
/// `TextField` does NOT inherit the enclosing `DefaultTextStyle` the way a
/// `Text` does -- it falls back to the Material theme's own body style --
/// so an input sitting beside 13px text renders at the theme's 16px and is
/// taller for that reason alone, entirely separately from its decoration.
///
/// Measured in a real `flutter test` with a real font loaded, a display
/// `Text` against the editor in the same cell:
///
/// | editor                        | height | delta |
/// | ----------------------------- | ------ | ----- |
/// | bare `TextField`              | 48.0   | +28   |
/// | + decoration only             | 24.0   | +4    |
/// | + decoration and this style   | 21.0   | +1    |
///
/// The residual 1px is the editable's own line box and is not reachable
/// from an authored stylesheet; it is recorded rather than chased.
///
/// Returns `None` when the part authors none of these, which keeps every
/// existing input emitting byte-identical Dart.
fn host_input_text_style_arg(
    node: &LayoutNode,
    part_styles: &HashMap<String, String>,
) -> Option<String> {
    let props = node
        .part_name
        .as_deref()
        .and_then(|part| part_styles.get(part))
        .map(String::as_str)
        .map(parse_style_props)
        .unwrap_or_default();

    let mut fields: Vec<String> = Vec::new();
    if let Some(color) = style_prop(&props, "color").and_then(|v| css_color_to_dart(v)) {
        fields.push(format!("color: {color}"));
    }
    // `and_then`, NOT `map`. Routing this through `parse_pixel_value`'s
    // "0 on anything unreadable" fallback turns `font-size: inherit`,
    // `90%` or `0.9rem` into `fontSize: 0` -- Dart that compiles and then
    // renders the input's text at zero size, invisible. That is the same
    // loud-to-silent trade as #15141's transparent brush, and the wrong
    // direction: dropping leaves the theme's size, which is visible and
    // merely unstyled.
    if let Some(size) = style_prop(&props, "font-size").and_then(|v| strict_pixel_length(v)) {
        fields.push(format!("fontSize: {size}"));
    }
    if let Some(spacing) = flutter_letter_spacing(&props) {
        fields.push(format!("letterSpacing: {spacing}"));
    }
    // Only the generic families Flutter resolves without a bundled asset.
    // A named family that is not registered silently falls back, so it is
    // dropped here rather than emitted as a string that means nothing.
    if let Some(family) = style_prop(&props, "font-family").and_then(|v| match v.trim() {
        "monospace" => Some("\"monospace\""),
        "serif" => Some("\"serif\""),
        "sans-serif" => Some("\"sans-serif\""),
        _ => None,
    }) {
        fields.push(format!("fontFamily: {family}"));
    }
    if let Some(weight) = flutter_font_weight(&props) {
        fields.push(format!("fontWeight: {weight}"));
    }

    (!fields.is_empty()).then(|| format!("TextStyle({})", fields.join(", ")))
}

/// Build the named event arguments supplied by a native text input callback.
/// A text input owns exactly one callback value, so zero- and one-payload
/// events are fully synthesised. For a malformed multi-payload binding we
/// still name every required constructor argument and fail loudly at runtime
/// instead of generating Dart that cannot compile.
fn host_input_event_args(
    emits: &[EmitDecl],
    emit_name: &str,
    value: &str,
) -> Result<String, PipelineEmitError> {
    let Some(emit) = emits.iter().find(|emit| emit.name == emit_name) else {
        // Retain the historical single-text-field fallback for direct emitter
        // callers that provide a layout without its interface emits.
        return Ok(format!("value: {value}"));
    };
    if emit.params.is_empty() {
        return Ok(String::new());
    }
    if emit.params.len() == 1 {
        let param = &emit.params[0];
        let field = to_camel_case_first_lower(&param.name);
        validate_slot_or_field_name(&field)?;
        let expression = match &param.r#type {
            EmitPayloadType::Text | EmitPayloadType::Color | EmitPayloadType::Component(_) => {
                value.to_string()
            }
            EmitPayloadType::Number => format!("double.tryParse({value}) ?? 0"),
            EmitPayloadType::Bool => format!("{value}.toLowerCase() == \"true\""),
        };
        return Ok(format!("{field}: {expression}"));
    }
    emit.params
        .iter()
        .map(|param| {
            let field = to_camel_case_first_lower(&param.name);
            validate_slot_or_field_name(&field)?;
            Ok(format!(
                "{field}: /* TODO: payload */ throw UnimplementedError()"
            ))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|parts| parts.join(", "))
}

/// `HostButton` → `ElevatedButton`. Label can be a string literal,
/// a slot ref, or empty; `disabled` toggles via `onPressed: null`.
fn emit_host_button(
    node: &LayoutNode,
    indent: usize,
    part_styles: &HashMap<String, String>,
    component: &str,
    emits: &[EmitDecl],
    ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    // `Semantics(excludeSemantics: true)` hides the button's own Text, so
    // an empty `label:` here leaves a button with no name at all (#15427).
    // A dynamic name therefore falls back to the visible label when it is
    // empty, and a literal "" counts as no name.
    let dynamic_name =
        |name: String, visible: &str| format!("(({name}).isEmpty ? ({visible}) : ({name}))");
    let visible_text: String = match find_prop_value(node, "label") {
        Some(LayoutPropValue::String(s)) => format!("\"{}\"", escape_dart_string(s)),
        Some(LayoutPropValue::SlotRef(name)) | Some(LayoutPropValue::Keyword(name)) => {
            let camel = to_camel_case_first_lower(name);
            validate_slot_or_field_name(&camel)?;
            camel
        }
        Some(LayoutPropValue::Expr(text)) => text.trim().to_string(),
        _ => "\"\"".to_string(),
    };
    let accessibility_label = match find_prop_value(node, "a11y-label") {
        Some(LayoutPropValue::String(label)) if label.is_empty() => None,
        Some(LayoutPropValue::String(label)) => Some(format!("\"{}\"", escape_dart_string(label))),
        Some(LayoutPropValue::SlotRef(name)) | Some(LayoutPropValue::Keyword(name)) => {
            let field = to_camel_case_first_lower(name);
            validate_slot_or_field_name(&field)?;
            Some(dynamic_name(field, &visible_text))
        }
        Some(LayoutPropValue::Expr(expr)) => {
            Some(dynamic_name(expr.trim().to_string(), &visible_text))
        }
        _ => None,
    };
    let label_expr: String = match find_prop_value(node, "label") {
        Some(LayoutPropValue::String(s)) => format!("Text(\"{}\")", escape_dart_string(s)),
        Some(LayoutPropValue::SlotRef(slot)) => {
            let camel = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&camel)?;
            format!("Text({camel})")
        }
        Some(LayoutPropValue::Keyword(name)) => {
            let camel = to_camel_case_first_lower(name);
            validate_slot_or_field_name(&camel)?;
            format!("Text({camel})")
        }
        Some(LayoutPropValue::Expr(text)) => format!("Text({})", text.trim()),
        _ => "Text(\"\")".to_string(),
    };

    // onPressed callback.  `disabled: true` (compile-time keyword)
    // overrides with `null`.  Otherwise dispatch the bound onTap
    // event — now that `component` is threaded down (after the
    // FormulaBar fix), we can finally produce a real
    // `dispatch(<Component>Event<Case>())` call.  Buttons have no
    // inherent payload; row-scoped single-payload events are handled
    // by the current behavior note below.
    // Current behavior: zero-payload events keep the `EventCase()`
    // shape, while single text-like/number payloads borrow the nearest
    // `For` item/index when present.
    let callback: String = if let Some(emit_name) =
        find_emit_ref_prop(node, "onClick").or_else(|| find_emit_ref_prop(node, "onTap"))
    {
        let case = pascalize(&strip_on_prefix(emit_name));
        validate_emit_name(&case)?;
        let args = emits
            .iter()
            .find(|e| e.name == *emit_name)
            .map(|e| host_button_event_args(e, ctx))
            .transpose()?
            .unwrap_or_default();
        format!("() => dispatch({component}Event{case}({args}))")
    } else {
        "() {}".to_string()
    };
    let disabled_expr = bool_prop_expression(node, "disabled")?;
    let semantics_enabled_expr = match disabled_expr.as_deref() {
        Some("true") => "false".to_string(),
        Some("false") | None => "true".to_string(),
        Some(disabled) => format!("!({disabled})"),
    };
    let on_pressed_expr = match disabled_expr.as_deref() {
        Some("true") => "null".to_string(),
        Some("false") | None => callback,
        Some(disabled) => format!("{disabled} ? null : {callback}"),
    };

    let part_font_size = authored_font_size(node, part_styles);
    let part_font_weight = authored_font_weight(node, part_styles);
    let part_text_style = if part_font_size.is_some() || part_font_weight.is_some() {
        let mut fields = Vec::new();
        if let Some(size) = part_font_size {
            fields.push(format!("fontSize: {size}"));
        }
        if let Some(weight) = part_font_weight {
            fields.push(format!("fontWeight: {weight}"));
        }
        Some(format!("TextStyle({})", fields.join(", ")))
    } else {
        None
    };
    let label_expr = match (font_size_expression(node)?, part_text_style) {
        (Some(size), base) => {
            let base = base.unwrap_or_else(|| "const TextStyle()".into());
            format!(
                "{}, style: ({base}).copyWith(fontSize: {size}))",
                label_expr.strip_suffix(')').unwrap()
            )
        }
        (None, Some(style)) => {
            format!("{}, style: {style})", label_expr.strip_suffix(')').unwrap())
        }
        (None, None) => label_expr,
    };

    let style_arg = host_button_style_arg(node, part_styles);
    let button =
        format!("ElevatedButton(onPressed: {on_pressed_expr}{style_arg}, child: {label_expr})");
    // UI86: the application-owned selected state rides on the same
    // `Semantics` node that names the button. A button with a state but no
    // authored name still needs that node, so it is named by its visible
    // label (the wrapper excludes the button's own semantics).
    let selected = host_button_selected_expression(node)?;
    let selected_arg = selected
        .as_deref()
        .map(|value| format!(", selected: {value}"))
        .unwrap_or_default();
    let label = match (accessibility_label, &selected) {
        (Some(label), _) => Some(label),
        (None, Some(_)) => Some(visible_text.clone()),
        (None, None) => None,
    };
    Ok(match label {
        Some(label) => format!(
            "{pad}Semantics(label: {label}, button: true, enabled: {semantics_enabled_expr}{selected_arg}, onTap: {on_pressed_expr}, excludeSemantics: true, child: {button})\n"
        ),
        None => format!("{pad}{button}\n"),
    })
}

/// The Dart `bool` for a `HostButton`'s `selected:` (UI86), or `None` when
/// the prop is absent or is not a state (a string or number, which the
/// artifact builder reports). Unlike `bool_prop_expression`, a loop binding
/// is accepted: the toolkit's call sites are inside `For`.
fn host_button_selected_expression(node: &LayoutNode) -> Result<Option<String>, PipelineEmitError> {
    match find_prop_value(node, "selected") {
        Some(LayoutPropValue::Keyword(keyword)) if keyword == "true" || keyword == "false" => {
            Ok(Some(keyword.clone()))
        }
        Some(LayoutPropValue::SlotRef(name)) | Some(LayoutPropValue::Keyword(name)) => {
            let camel = to_camel_case_first_lower(name);
            validate_slot_or_field_name(&camel)?;
            Ok(Some(format!("_mosaicTruthy({camel})")))
        }
        Some(LayoutPropValue::Expr(expression)) if !expression.trim().is_empty() => {
            Ok(Some(format!("_mosaicTruthy(({}))", expression.trim())))
        }
        _ => Ok(None),
    }
}

/// Whether a `HostButton`'s authored `selected:` reaches
/// `Semantics(selected:)`. The artifact builder asks this same predicate.
pub fn host_button_selected_is_native(node: &LayoutNode) -> bool {
    matches!(host_button_selected_expression(node), Ok(Some(_)))
}

fn host_button_event_args(emit: &EmitDecl, ctx: TableCtx) -> Result<String, PipelineEmitError> {
    if emit.params.is_empty() {
        return Ok(String::new());
    }
    if emit.params.len() == 1 {
        let param = &emit.params[0];
        let field = to_camel_case_first_lower(&param.name);
        validate_slot_or_field_name(&field)?;
        let expr = host_button_payload_expr(&param.r#type, ctx)
            .unwrap_or_else(|| "/* TODO: payload */ throw UnimplementedError()".to_string());
        return Ok(format!("{field}: {expr}"));
    }
    emit.params
        .iter()
        .map(|param| {
            let field = to_camel_case_first_lower(&param.name);
            validate_slot_or_field_name(&field)?;
            Ok(format!(
                "{field}: /* TODO: payload */ throw UnimplementedError()"
            ))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|parts| parts.join(", "))
}

fn host_button_payload_expr(t: &EmitPayloadType, ctx: TableCtx) -> Option<String> {
    match t {
        EmitPayloadType::Text | EmitPayloadType::Color | EmitPayloadType::Component(_) => {
            ctx.for_item.map(str::to_string)
        }
        EmitPayloadType::Number => ctx.for_index.map(str::to_string),
        EmitPayloadType::Bool => None,
    }
}

/// Lower a styled Mosaic button part into a Flutter `ButtonStyle`.
///
/// This intentionally covers the same conservative subset the component
/// packages already use: fill colour, foreground colour, border, corner
/// radius, and padding. Unknown CSS-shaped props stay ignored here rather
/// than leaking untranslated style text into Dart.
fn host_button_style_arg(node: &LayoutNode, part_styles: &HashMap<String, String>) -> String {
    let Some(part) = node.part_name.as_deref() else {
        return String::new();
    };
    let style_props = part_styles.get(part).map(String::as_str).unwrap_or("");
    let props = parse_style_props(style_props);
    let layers = collect_cell_state_layers(node, part, part_styles);
    let mut style_parts: Vec<String> = Vec::new();

    let base_background = style_prop(&props, "background")
        .or_else(|| style_prop(&props, "background-color"))
        .and_then(|v| css_color_to_dart(v));
    if base_background.is_some() || layers.iter().any(|layer| layer.background.is_some()) {
        let color = state_color_expr(
            &layers,
            |layer| layer.background.as_ref(),
            base_background.as_deref().unwrap_or("Colors.transparent"),
        );
        style_parts.push(format!("backgroundColor: WidgetStatePropertyAll({color})"));
    }
    let base_foreground = style_prop(&props, "color").and_then(|v| css_color_to_dart(v));
    if base_foreground.is_some() || layers.iter().any(|layer| layer.text_color.is_some()) {
        let color = state_color_expr(
            &layers,
            |layer| layer.text_color.as_ref(),
            base_foreground.as_deref().unwrap_or("null"),
        );
        style_parts.push(format!("foregroundColor: WidgetStatePropertyAll({color})"));
    }
    // UI41, #12028 item 1 — Material's `ElevatedButton` already has a
    // first-class `elevation` concept (a real, depth-scaling shadow —
    // verified via a real widget-test golden render), so a styled
    // `HostButton` reads its native property directly instead of a
    // `BoxShadow` hack. Base props only (see `elevation_tier`'s doc
    // comment).
    if let Some(tier) = elevation_tier(&props) {
        style_parts.push(format!(
            "elevation: WidgetStatePropertyAll({})",
            tier.button_elevation()
        ));
    }
    let base_padding = flutter_padding_edges(&props);
    if base_padding.is_some() || layers.iter().any(|layer| layer.padding.is_some()) {
        if layers.iter().all(|layer| layer.padding.is_none()) {
            let edges = base_padding.unwrap_or_else(|| std::array::from_fn(|_| "0".into()));
            style_parts.push(format!(
                "padding: WidgetStatePropertyAll({})",
                flutter_edge_insets(&edges, true)
            ));
        } else {
            let edges = base_padding.unwrap_or_else(|| std::array::from_fn(|_| "0".into()));
            let padding = std::array::from_fn(|index| {
                state_color_expr(
                    &layers,
                    |layer| layer.padding.as_ref(),
                    edges[index].as_str(),
                )
            });
            style_parts.push(format!(
                "padding: WidgetStatePropertyAll({})",
                flutter_edge_insets(&padding, false)
            ));
        }
    }

    let base_border_color = style_prop(&props, "border-color").and_then(|v| css_color_to_dart(v));
    let border_color = (base_border_color.is_some()
        || layers.iter().any(|layer| layer.border_color.is_some()))
    .then(|| {
        state_color_expr(
            &layers,
            |layer| layer.border_color.as_ref(),
            base_border_color.as_deref().unwrap_or("Colors.transparent"),
        )
    });
    let base_border_width = style_prop(&props, "border-width").map(|v| parse_pixel_value(v));
    let border_width = (base_border_width.is_some()
        || layers.iter().any(|layer| layer.border_width.is_some()))
    .then(|| {
        state_color_expr(
            &layers,
            |layer| layer.border_width.as_ref(),
            base_border_width.as_deref().unwrap_or("0"),
        )
    });
    let border_radius = style_prop(&props, "border-radius").map(|v| parse_pixel_value(v));
    let mut shape_args: Vec<String> = Vec::new();
    if let Some(radius) = border_radius {
        shape_args.push(format!("borderRadius: BorderRadius.circular({radius})"));
    }
    if border_color.is_some() || border_width.is_some() {
        let mut side_args: Vec<String> = Vec::new();
        if let Some(color) = border_color {
            side_args.push(format!("color: {color}"));
        }
        if let Some(width) = border_width {
            side_args.push(format!("width: {width}"));
        }
        shape_args.push(format!("side: BorderSide({})", side_args.join(", ")));
    }
    if !shape_args.is_empty() {
        style_parts.push(format!(
            "shape: WidgetStatePropertyAll(RoundedRectangleBorder({}))",
            shape_args.join(", ")
        ));
    }

    if let Some(alignment) = supported_text_align(&props) {
        style_parts.push(format!("alignment: {}", text_align_to_alignment(alignment)));
    }

    if style_parts.is_empty() {
        return String::new();
    }

    // Material's own minimum, which nothing in the `.msl` asked for.
    //
    // `ElevatedButton` defaults to `minimumSize: Size(64, 36)`, so an
    // authored `padding: 3` around a one-glyph label still measured
    // 64x48 -- the toggle in Trestle's task row is exactly that shape
    // (#14858). Measured across the whole app before changing anything:
    // EVERY button came back exactly 48.0 high, and the two narrowest
    // were exactly 64.0 wide, which is the default floor rather than
    // anything the design chose.
    //
    // `Size.zero` hands the size back to the authored padding. This is
    // deliberately NOT paired with `tapTargetSize: shrinkWrap`: that
    // would also shrink the TOUCH target below the 48dp accessibility
    // minimum. Leaving `tapTargetSize` at its default keeps the padded
    // hit area while letting the painted box follow the design, which is
    // the whole point of the two being separate properties.
    style_parts.push("minimumSize: WidgetStatePropertyAll(Size.zero)".to_string());

    format!(", style: ButtonStyle({})", style_parts.join(", "))
}

/// `HostCheckbox` → `Checkbox`. `indeterminate:` (`#13006`) lowers to
/// Flutter's own tri-state mode: `tristate: true` plus a nullable
/// `value` expression (`null` renders the dash). See
/// `checkbox_indeterminate_expr` for how the condition is derived.
///
/// The `onChanged` callback needs no special-casing for tri-state:
/// `Checkbox.onChanged` is always `void Function(bool?)` even in
/// two-state mode, and `host_checkbox_event_args` already treats its
/// `v` parameter as nullable (`v ?? false`).
fn emit_host_checkbox(
    node: &LayoutNode,
    indent: usize,
    _part_styles: &HashMap<String, String>,
    component: &str,
    emits: &[EmitDecl],
    ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    // A slot keeps its bare name (a Bool slot). Inside a `For` the state is
    // usually a row expression such as `row[4]`, a "1"/"" text marker, so a
    // loop binding or expression is read by truthiness (UI29-2 §2.1).
    let checked_expr: String = match find_prop_value(node, "checked") {
        Some(LayoutPropValue::SlotRef(slot)) => {
            let camel = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&camel)?;
            camel
        }
        Some(LayoutPropValue::Keyword(k)) if k == "true" || k == "false" => k.clone(),
        Some(LayoutPropValue::Keyword(binding)) => {
            let camel = to_camel_case_first_lower(binding);
            validate_slot_or_field_name(&camel)?;
            format!("_mosaicTruthy({camel})")
        }
        Some(LayoutPropValue::Expr(expression)) if !expression.trim().is_empty() => {
            format!("_mosaicTruthy(({}))", expression.trim())
        }
        _ => "false".to_string(),
    };
    // The label is a sibling Text widget if bound; the bare Checkbox
    // doesn't carry an inline label like CheckboxListTile would. It takes
    // the same forms as a HostButton label, so a row can name itself.
    let label: Option<String> = match find_prop_value(node, "label") {
        Some(LayoutPropValue::String(s)) => Some(format!("Text(\"{}\")", escape_dart_string(s))),
        Some(LayoutPropValue::SlotRef(name)) | Some(LayoutPropValue::Keyword(name)) => {
            let camel = to_camel_case_first_lower(name);
            validate_slot_or_field_name(&camel)?;
            Some(format!("Text({camel})"))
        }
        Some(LayoutPropValue::Expr(text)) if !text.trim().is_empty() => {
            Some(format!("Text({})", text.trim()))
        }
        _ => None,
    };

    // onToggle dispatch wiring.  Mirrors the HostInput onChange
    // pattern: look up the `onToggle` emit ref, derive
    // `<Component>Event<Case>(value: v)` where `v` is Flutter's
    // Checkbox's new-bool payload.  If no `onToggle` binding is
    // present, the callback is a no-op so the Checkbox still
    // renders interactive.
    let on_changed_body: String = if let Some(emit_name) = find_emit_ref_prop(node, "onToggle") {
        let case = pascalize(&strip_on_prefix(emit_name));
        validate_emit_name(&case)?;
        let args = emits
            .iter()
            .find(|emit| emit.name == *emit_name)
            .map(|emit| host_checkbox_event_args(emit, ctx))
            .transpose()?
            .unwrap_or_default();
        format!("dispatch({component}Event{case}({args}))")
    } else {
        "/* no onToggle bound */".to_string()
    };
    let (value_expr, tristate_attr) = match checkbox_indeterminate_expr(node)? {
        Some(cond) => (
            format!("{cond} ? null : {checked_expr}"),
            "tristate: true, ",
        ),
        None => (checked_expr, ""),
    };
    let body = format!(
        "material.Checkbox(value: {value_expr}, {tristate_attr}onChanged: (v) {{ {on_changed_body}; }})"
    );
    let inner = match label {
        Some(l) => format!("Row(children: [{body}, {l}])"),
        None => body,
    };
    Ok(format!("{pad}{inner}\n"))
}

/// Whether `indeterminate:` is authored in a form the emitter can act
/// on, and if so, the Dart boolean expression that is `true` while the
/// checkbox should render mixed (`null` value). Mirrors XAML's
/// `IsThreeState` treatment: a `SlotRef`/`Expr` value can't be
/// evaluated at compile time, so its *presence* unconditionally routes
/// to `tristate: true` — the runtime value decides whether `null` (the
/// mixed dash) is actually shown.
fn checkbox_indeterminate_expr(node: &LayoutNode) -> Result<Option<String>, PipelineEmitError> {
    match find_prop_value(node, "indeterminate") {
        Some(LayoutPropValue::Keyword(k)) if k == "true" => Ok(Some("true".to_string())),
        Some(LayoutPropValue::SlotRef(slot)) => {
            let camel = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&camel)?;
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

/// Returns whether a HostCheckbox's authored `indeterminate:` value (if
/// any) lowers to real tri-state rendering (`#13006`).
///
/// Package capability analysis calls this same predicate so strict-
/// profile reporting cannot drift from `emit_host_checkbox`'s actual
/// lowering.
pub fn host_checkbox_has_native_semantics(node: &LayoutNode) -> bool {
    matches!(checkbox_indeterminate_expr(node), Ok(Some(_)))
}

/// The named arguments a `HostCheckbox`'s `onToggle` event receives
/// (UI29-2 §2.1.1). An `( index : number )` emit inside a `For` gets the row
/// index, exactly as a `HostButton` would: the toggle alone cannot say which
/// row of a list changed. Every other shape reads Flutter's nullable new
/// value `v`.
fn host_checkbox_event_args(emit: &EmitDecl, ctx: TableCtx) -> Result<String, PipelineEmitError> {
    if matches!(emit.params.as_slice(), [param] if param.r#type == EmitPayloadType::Number) {
        return host_button_event_args(emit, ctx);
    }
    emit.params
        .iter()
        .map(|param| {
            let field = to_camel_case_first_lower(&param.name);
            validate_slot_or_field_name(&field)?;
            let value = match &param.r#type {
                EmitPayloadType::Bool => "v ?? false",
                EmitPayloadType::Number => "(v ?? false) ? 1 : 0",
                EmitPayloadType::Text | EmitPayloadType::Color => "(v ?? false).toString()",
                EmitPayloadType::Component(_) => "throw UnimplementedError()",
            };
            Ok(format!("{field}: {value}"))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|parts| parts.join(", "))
}

/// `HostRadio` → `Radio<String>`.
///
/// ## Group coordination (`#13007`)
///
/// A literal `group: "..."` shared by 2+ resolvable `HostRadio`s
/// anywhere in the component (see [`collect_radio_group_members`]) gets
/// a synthesized shared `groupValue` — the SAME nested-ternary
/// expression emitted at every member's own call site (see
/// [`radio_group_value_chain`]). Flutter's `Radio<T>` computes its
/// checked state as `value == groupValue`, so sharing one reactive
/// expression across siblings gives real native mutual exclusion with
/// zero restructuring of the widget tree — no ancestor wrapper, no
/// change to `onChanged` (each radio still dispatches its own
/// `onSelect` independently; exclusivity comes entirely from
/// `groupValue`, not from a shared handler).
///
/// A `slot:`-bound group, or a literal value with no qualifying peer,
/// keeps the pre-#13007 behavior: the radio's own `group` slot (if any)
/// becomes `groupValue` directly, otherwise `groupValue` is `null` and
/// the radio always renders unselected — a real pre-existing gap this
/// fix does not attempt to paper over for the ungroupable cases.
fn emit_host_radio(
    node: &LayoutNode,
    indent: usize,
    _part_styles: &HashMap<String, String>,
    component: &str,
    emits: &[EmitDecl],
    ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let value_expr: String = if let Some(s) = find_string_prop(node, "value") {
        format!("\"{}\"", escape_dart_string(s))
    } else if let Some(slot) = find_slot_ref_prop(node, "value") {
        let camel = to_camel_case_first_lower(slot);
        validate_slot_or_field_name(&camel)?;
        camel
    } else {
        "\"\"".to_string()
    };
    let synthesized_group_value = find_string_prop(node, "group").and_then(|g| {
        ctx.radio_group_members
            .and_then(|groups| groups.get(g))
            .map(|members| radio_group_value_chain(members))
    });
    let group_value_expr: String = if let Some(chain) = synthesized_group_value {
        chain
    } else if let Some(slot) = find_slot_ref_prop(node, "group") {
        let camel = to_camel_case_first_lower(slot);
        validate_slot_or_field_name(&camel)?;
        camel
    } else {
        // Either no `group:` authored, or a literal value with no
        // qualifying peer (see doc comment) — `null` renders unselected,
        // matching the pre-#13007 behavior for these cases exactly.
        "null".to_string()
    };

    let label: Option<String> = if let Some(s) = find_string_prop(node, "label") {
        Some(format!("Text(\"{}\")", escape_dart_string(s)))
    } else if let Some(slot) = find_slot_ref_prop(node, "label") {
        let camel = to_camel_case_first_lower(slot);
        validate_slot_or_field_name(&camel)?;
        Some(format!("Text({camel})"))
    } else {
        None
    };

    // onSelect dispatch wiring.  Flutter's `Radio.onChanged(T?)`
    // fires with the newly-selected value; we forward it as the
    // `value` field of the dispatched event.
    let on_changed_body: String = if let Some(emit_name) = find_emit_ref_prop(node, "onSelect") {
        let case = pascalize(&strip_on_prefix(emit_name));
        validate_emit_name(&case)?;
        let args = emits
            .iter()
            .find(|emit| emit.name == *emit_name)
            .map(host_radio_event_args)
            .transpose()?
            .unwrap_or_default();
        format!("dispatch({component}Event{case}({args}))")
    } else {
        "/* no onSelect bound */".to_string()
    };
    let body = format!(
        "material.Radio<String>(value: {value_expr}, groupValue: {group_value_expr}, onChanged: (v) {{ {on_changed_body}; }})"
    );
    let inner = match label {
        Some(l) => format!("Row(children: [{body}, {l}])"),
        None => body,
    };
    Ok(format!("{pad}{inner}\n"))
}

fn host_radio_event_args(emit: &EmitDecl) -> Result<String, PipelineEmitError> {
    emit.params
        .iter()
        .map(|param| {
            let field = to_camel_case_first_lower(&param.name);
            validate_slot_or_field_name(&field)?;
            let value = match &param.r#type {
                EmitPayloadType::Text | EmitPayloadType::Color => "v ?? \"\"",
                EmitPayloadType::Number => "num.tryParse(v ?? \"\") ?? 0",
                EmitPayloadType::Bool => "(v ?? \"\").isNotEmpty",
                EmitPayloadType::Component(_) => "throw UnimplementedError()",
            };
            Ok(format!("{field}: {value}"))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|parts| parts.join(", "))
}

/// Lower `HostSlider` to Flutter Material's native adjustable slider.
///
/// Flutter already exposes the portable split directly: `onChanged` fires for
/// every drag tick and `onChangeEnd` carries the final released value. Positive
/// Mosaic steps become Flutter divisions (intervals, rather than Compose's
/// interior-stop count); `step: 0` leaves `divisions` unset for continuous
/// motion.
fn emit_host_slider(
    node: &LayoutNode,
    indent: usize,
    component: &str,
    emits: &[EmitDecl],
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let number_expr = |name: &str, default: &str| -> Result<String, PipelineEmitError> {
        match find_prop_value(node, name) {
            Some(LayoutPropValue::SlotRef(slot)) => {
                let field = to_camel_case_first_lower(slot);
                validate_slot_or_field_name(&field)?;
                Ok(field)
            }
            Some(LayoutPropValue::Number(number)) => Ok(number.to_string()),
            Some(LayoutPropValue::Expr(expression)) => Ok(expression.clone()),
            _ => Ok(default.to_string()),
        }
    };
    let value = number_expr("value", "0")?;
    let min = number_expr("min", "0")?;
    let max = number_expr("max", "100")?;
    let disabled = bool_prop_expression(node, "disabled")?.unwrap_or_else(|| "false".into());

    let event_callback = |prop: &str| -> Result<Option<String>, PipelineEmitError> {
        let Some(emit_name) = find_emit_ref_prop(node, prop) else {
            return Ok(None);
        };
        let case = pascalize(&strip_on_prefix(emit_name));
        validate_emit_name(&case)?;
        let args = emits
            .iter()
            .find(|emit| emit.name == *emit_name)
            .map(host_slider_event_args)
            .transpose()?
            .unwrap_or_default();
        Ok(Some(format!(
            "(value) {{ dispatch({component}Event{case}({args})); }}"
        )))
    };
    let on_change =
        event_callback("onChange")?.unwrap_or_else(|| "(value) { /* no onChange bound */ }".into());
    let on_commit = event_callback("onCommit")?;

    let divisions = match find_prop_value(node, "step") {
        Some(LayoutPropValue::Number(step)) if *step > 0.0 => {
            let range = match (find_prop_value(node, "min"), find_prop_value(node, "max")) {
                (Some(LayoutPropValue::Number(min)), Some(LayoutPropValue::Number(max))) => {
                    max - min
                }
                _ => 100.0,
            };
            Some(((range / step).round() as i64).max(1).to_string())
        }
        Some(LayoutPropValue::Number(_)) => None,
        Some(LayoutPropValue::SlotRef(_) | LayoutPropValue::Expr(_)) => {
            let step_expr = number_expr("step", "1")?;
            let intervals = format!(
                "((({max}).toDouble() - ({min}).toDouble()) / ({step_expr}).toDouble()).round()"
            );
            Some(format!(
                "({step_expr}).toDouble() > 0 ? ({intervals} < 1 ? 1 : {intervals}) : null"
            ))
        }
        _ => Some("100".to_string()),
    };

    let mut args = vec![
        format!("value: ({value}).toDouble()"),
        format!("min: ({min}).toDouble()"),
        format!("max: ({max}).toDouble()"),
        format!("onChanged: {disabled} ? null : {on_change}"),
    ];
    if let Some(on_commit) = on_commit {
        args.push(format!("onChangeEnd: {disabled} ? null : {on_commit}"));
    }
    if let Some(divisions) = divisions {
        args.push(format!("divisions: {divisions}"));
    }
    let slider = format!("material.Slider({})", args.join(", "));
    let output = match find_prop_value(node, "a11y-label") {
        Some(LayoutPropValue::String(label)) => format!(
            "Semantics(label: \"{}\", child: {slider})",
            escape_dart_string(label)
        ),
        Some(LayoutPropValue::SlotRef(slot)) => {
            let field = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&field)?;
            format!("Semantics(label: {field}, child: {slider})")
        }
        _ => slider,
    };
    Ok(format!("{pad}{output}\n"))
}

fn host_slider_event_args(emit: &EmitDecl) -> Result<String, PipelineEmitError> {
    emit.params
        .iter()
        .map(|param| {
            let field = to_camel_case_first_lower(&param.name);
            validate_slot_or_field_name(&field)?;
            let value = match &param.r#type {
                EmitPayloadType::Number => "value",
                EmitPayloadType::Text | EmitPayloadType::Color => "value.toString()",
                EmitPayloadType::Bool => "value != 0",
                EmitPayloadType::Component(_) => "throw UnimplementedError()",
            };
            Ok(format!("{field}: {value}"))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|parts| parts.join(", "))
}

/// Lower `HostProgressRing` to Flutter's native `CircularProgressIndicator`
/// in its determinate form (`value: fraction`) — the real accessible
/// progress semantics and native visuals a `Box`+`Box` CSS conic-gradient
/// trick can't provide (#13176). The same widget already renders
/// indeterminate for `Icon(glyph: "spinner")` (see
/// `semantic_glyph_flutter_widget`); the determinate form is the
/// identical widget with an explicit `value:` argument.
///
/// Unlike WinUI's `ProgressRing` (real `Width`/`Height`
/// DependencyProperties), `CircularProgressIndicator` has no size
/// parameters of its own — it sizes to fill whatever constraints its
/// parent gives it. `Path`'s `CustomPaint` circles hit an analogous
/// gap; here that's `SizedBox(width:, height:, child: ...)`, reading
/// the same `width`/`height` style props every other primitive's
/// part-style lookup already resolves — omitted from the `SizedBox`
/// args entirely when unset, matching how every other Box-style
/// sizing prop in this file only emits what's actually styled.
///
/// `value` is required and supports the same `Number`/`SlotRef`/`Expr`
/// three-way binding every other numeric prop has — unlike `Path`'s
/// geometry props, this MUST support live binding, since the entire
/// point is rendering a live `ring-percent-value`. Mosaic's `value` is
/// a 0..100 percent; Flutter's `value` is a 0.0..1.0 fraction, so this
/// divides by 100.0 in the generated Dart.
fn emit_host_progress_ring(
    node: &LayoutNode,
    indent: usize,
    part_styles: &HashMap<String, String>,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let value_expr = required_progress_ring_value(node)?;

    let style_props = node
        .part_name
        .as_deref()
        .and_then(|p| part_styles.get(p).map(String::as_str))
        .unwrap_or("");
    let m = parse_style_props(style_props);
    let mut sized_args = Vec::new();
    if let Some(w) = style_prop(&m, "width") {
        sized_args.push(format!("width: {}", parse_pixel_value(w)));
    }
    if let Some(h) = style_prop(&m, "height") {
        sized_args.push(format!("height: {}", parse_pixel_value(h)));
    }
    sized_args.push(format!(
        "child: CircularProgressIndicator(value: ({value_expr}).toDouble() / 100.0)"
    ));
    let sized = format!("SizedBox({})", sized_args.join(", "));

    let output = match find_prop_value(node, "a11y-label") {
        Some(LayoutPropValue::String(label)) => format!(
            "Semantics(label: \"{}\", child: {sized})",
            escape_dart_string(label)
        ),
        Some(LayoutPropValue::SlotRef(slot)) => {
            let field = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&field)?;
            format!("Semantics(label: {field}, child: {sized})")
        }
        _ => sized,
    };

    Ok(format!("{pad}{output}\n"))
}

/// Read the required `value` prop's `Number`/`SlotRef`/`Expr` three-way
/// binding — a missing prop is a clear compile error, not a silent
/// default (unlike `HostSlider`'s optional `min`/`max`/`step`, which
/// fall back to a sensible default when absent).
fn required_progress_ring_value(node: &LayoutNode) -> Result<String, PipelineEmitError> {
    match find_prop_value(node, "value") {
        Some(LayoutPropValue::SlotRef(slot)) => {
            let field = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&field)?;
            Ok(field)
        }
        Some(LayoutPropValue::Number(number)) => Ok(number.to_string()),
        Some(LayoutPropValue::Expr(expression)) => Ok(expression.clone()),
        _ => Err(PipelineEmitError::UnknownPrimitive(
            "HostProgressRing missing required prop 'value:'".to_string(),
        )),
    }
}

/// Deepest nest of `collapse: auto` navigation splits the Flutter emitter will
/// lower (#15851). Each level doubles the emitted copies of everything beneath
/// it, so 6 levels is already 64 copies of the innermost pane — far past any
/// real app (Trestle nests none; a mail-style app nests one). The layout parser
/// caps *recursion* at `MAX_RULE_DEPTH = 100`, which bounds nothing here:
/// 30 nested splits parse in ~60 lines and would ask for 2^30 copies.
const MAX_DUPLICATING_SPLIT_DEPTH: u32 = 6;

/// Lower UI29-6's pane/detail primitive to Flutter's platform composition.
/// At regular widths the pane and detail are side-by-side. At compact widths
/// the pane becomes a Material `Drawer` owned by a `Scaffold`, so Flutter
/// provides the edge gesture, route semantics, and drawer lifecycle. Flutter
/// has no first-party adaptive split widget, so `collapse: auto` remains
/// recorded separately as the non-gating
/// `interaction.navigation-split-collapse-static` behaviour degradation.
fn emit_host_navigation_split(
    node: &LayoutNode,
    indent: usize,
    part_styles: &HashMap<String, String>,
    component: &str,
    emits: &[EmitDecl],
    ctx: TableCtx,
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
            format!("\"{}\"", escape_dart_string(value))
        }
        Some(LayoutPropValue::SlotRef(name)) | Some(LayoutPropValue::Keyword(name)) => {
            let field = to_camel_case_first_lower(name);
            validate_slot_or_field_name(&field)?;
            field
        }
        Some(LayoutPropValue::Expr(expression)) => expression.trim().to_string(),
        Some(LayoutPropValue::Number(number)) => {
            format!("\"{number}\"")
        }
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
    // `collapse: auto` emits both children twice (regular Row + compact
    // Drawer), so every descendant is counted one level deeper; `never` emits
    // once and adds nothing. Shadowing `ctx` carries the count into all four
    // child emissions below.
    let ctx = if pinned {
        ctx
    } else {
        if ctx.duplicating_split_depth >= MAX_DUPLICATING_SPLIT_DEPTH {
            return Err(PipelineEmitError::UnknownPrimitive(format!(
                "HostNavigationSplit: more than {MAX_DUPLICATING_SPLIT_DEPTH} nested `collapse: auto` \
                 splits — each doubles the emitted Flutter code (2^depth copies); \
                 nest fewer, or use `collapse: never` for inner splits"
            )));
        }
        TableCtx {
            duplicating_split_depth: ctx.duplicating_split_depth + 1,
            ..ctx
        }
    };

    let pane_width = match find_prop_value(node, "pane-width") {
        None => None,
        Some(LayoutPropValue::Number(width)) => Some(width.to_string()),
        Some(_) => {
            return Err(PipelineEmitError::UnknownPrimitive(
                "HostNavigationSplit `pane-width` takes a number".to_string(),
            ));
        }
    };

    let pad = " ".repeat(indent);
    let inner = " ".repeat(indent + 2);
    let body = " ".repeat(indent + 4);
    let child = " ".repeat(indent + 6);

    let pane_regular = emit_widget_tree(
        pane,
        indent + 6,
        part_styles,
        component,
        emits,
        TableCtx {
            width_bounded: pane_width.is_some() || ctx.width_bounded,
            ..ctx
        },
    )?;
    let pane_regular = pane_regular.trim_start().trim_end_matches('\n');
    let detail_regular = emit_widget_tree(
        detail,
        indent + 6,
        part_styles,
        component,
        emits,
        TableCtx {
            width_bounded: true,
            ..ctx
        },
    )?;
    let detail_regular = detail_regular.trim_start().trim_end_matches('\n');

    let pane_semantics = format!(
        "Semantics(\n{child}  container: true,\n{child}  label: {title},\n{child}  child: {pane_regular},\n{child})"
    );
    let regular_pane = match &pane_width {
        Some(width) => format!(
            "SizedBox(\n{child}  width: {width},\n{child}  child: {pane_semantics},\n{child})"
        ),
        None => pane_semantics,
    };
    let regular = format!(
        "Row(\n{body}children: [\n{child}{regular_pane},\n{child}Expanded(\n{child}  child: {detail_regular},\n{child}),\n{body}],\n{inner})"
    );

    if pinned {
        return Ok(format!("{pad}{regular}\n"));
    }

    let pane_compact = emit_widget_tree(
        pane,
        indent + 8,
        part_styles,
        component,
        emits,
        TableCtx {
            width_bounded: true,
            ..ctx
        },
    )?;
    let pane_compact = pane_compact.trim_start().trim_end_matches('\n');
    let detail_compact = emit_widget_tree(
        detail,
        indent + 6,
        part_styles,
        component,
        emits,
        TableCtx {
            width_bounded: true,
            ..ctx
        },
    )?;
    let detail_compact = detail_compact.trim_start().trim_end_matches('\n');
    let drawer_width = pane_width
        .as_ref()
        .map(|width| format!("{child}    width: {width},\n"))
        .unwrap_or_default();

    // #15834 -- the button that opens the pane.
    //
    // The compact branch used to be `Scaffold(drawer: …, body: …)` and
    // nothing else. Flutter draws the hamburger that opens a drawer only
    // from an `AppBar`, and this Scaffold has none, so the pane could be
    // opened by an edge-drag gesture and by nothing else. Measured on the
    // generated fixture at 500px: 0 AppBars, 0 IconButtons, 0 buttons of
    // any kind, and ZERO actionable nodes in the whole semantics tree. A
    // keyboard user could not reach the navigation pane; a screen reader
    // had nothing to activate. In the primitive whose stated reason to
    // exist (UI29-6 §3) is that a pane is a landmark a screen-reader user
    // navigates by.
    //
    // An `AppBar` would supply the button for free, but it also draws a
    // title bar the layout never asked for -- the same objection the XAML
    // lowering raised against NavigationView's settings row. So the button
    // is explicit instead: a real `IconButton`, which is focusable, has a
    // tooltip, and carries that tooltip into semantics as its label.
    //
    // It is named with `pane-title`, so what the screen reader announces is
    // the pane the author named rather than a generic string this emitter
    // invented.
    //
    // Both `semanticLabel` and `tooltip`, because that is what Flutter's own
    // drawer button does. Measured against a stock `Scaffold(appBar:,
    // drawer:)`: its hamburger reports `label="Open navigation menu"` AND
    // `tooltip="Open navigation menu"`. A `tooltip` alone leaves the label
    // empty, and an unnamed button is barely better than no button.
    //
    // `Scaffold.of(context)` needs a context BELOW the Scaffold, hence the
    // `Builder`; without it this throws at runtime rather than failing to
    // compile.
    Ok(format!(
        "{pad}LayoutBuilder(\n\
         {inner}builder: (_, constraints) {{\n\
         {body}if (constraints.maxWidth < 600) {{\n\
         {child}return Scaffold(\n\
         {child}  drawer: Drawer(\n\
         {drawer_width}\
         {child}    child: Semantics(\n\
         {child}      container: true,\n\
         {child}      label: {title},\n\
         {child}      child: {pane_compact},\n\
         {child}    ),\n\
         {child}  ),\n\
         {child}  body: Builder(\n\
         {child}    builder: (context) => Column(\n\
         {child}      crossAxisAlignment: CrossAxisAlignment.start,\n\
         {child}      children: [\n\
         {child}        SafeArea(\n\
         {child}          bottom: false,\n\
         {child}          child: IconButton(\n\
         {child}            icon: Icon(Icons.menu, semanticLabel: {title}),\n\
         {child}            tooltip: {title},\n\
         {child}            onPressed: () => Scaffold.of(context).openDrawer(),\n\
         {child}          ),\n\
         {child}        ),\n\
         {child}        Expanded(child: {detail_compact}),\n\
         {child}      ],\n\
         {child}    ),\n\
         {child}  ),\n\
         {child});\n\
         {body}}}\n\
         {body}return {regular};\n\
         {inner}}},\n\
         {pad})\n"
    ))
}

/// `HostScroll` → `SingleChildScrollView`. Multi-child case wraps
/// the children in a `Column`. The legacy Mosaic spec keeps
/// `HostScroll` direction-agnostic; Flutter's default is vertical
/// scroll which matches the most common use case.
fn emit_host_scroll(
    node: &LayoutNode,
    indent: usize,
    part_styles: &HashMap<String, String>,
    component: &str,
    emits: &[EmitDecl],
    ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);

    // UI61 -- the axis.
    //
    // Flutter has no two-axis scroll view, so `both` is the idiomatic
    // composition: a vertical `SingleChildScrollView` wrapping a
    // horizontal one. That makes the INNER view the horizontal one
    // whenever the axis scrolls horizontally at all, and adds an outer
    // vertical wrapper only for `both`.
    //
    // `vertical` emits a bare `SingleChildScrollView` -- Flutter's own
    // default -- so every layout that never names an axis produces
    // byte-identical Dart to what it did before UI61.
    let axis = ScrollAxis::of(node);
    let child_ctx = TableCtx {
        direct_row_child: false,
        direct_column_child: false,
        width_bounded: ctx.width_bounded && !axis.scrolls_horizontally(),
        height_bounded: ctx.height_bounded && !axis.scrolls_vertically(),
        ..ctx
    };
    let nest = axis == ScrollAxis::Both;
    let base = indent + if nest { 2 } else { 0 };
    let bpad = " ".repeat(base);
    let dir = if axis.scrolls_horizontally() {
        format!("{bpad}  scrollDirection: Axis.horizontal,\n")
    } else {
        String::new()
    };

    let core = if node.children.is_empty() {
        if axis.scrolls_horizontally() {
            format!("{bpad}const SingleChildScrollView(scrollDirection: Axis.horizontal)\n")
        } else {
            format!("{bpad}const SingleChildScrollView()\n")
        }
    } else if node.children.len() == 1 {
        let child = emit_widget_tree(
            &node.children[0],
            base + 2,
            part_styles,
            component,
            emits,
            child_ctx,
        )?;
        let child = child.trim_end_matches('\n');
        format!("{bpad}SingleChildScrollView(\n{dir}{bpad}  child: {child},\n{bpad})\n")
    } else {
        // Multi-child path. Use the paired walker so an `If`/`Else`
        // sibling pair (Cell-style conditionals inside a scroll viewport)
        // is consumed correctly.
        let children = emit_paired_children(
            &node.children,
            base + 6,
            part_styles,
            component,
            emits,
            child_ctx,
        )?;
        format!(
            "{bpad}SingleChildScrollView(\n{dir}{bpad}  child: Column(\n{bpad}    children: [\n{children}{bpad}    ],\n{bpad}  ),\n{bpad})\n"
        )
    };

    if nest {
        let inner = core.trim_start().trim_end_matches('\n');
        Ok(format!(
            "{pad}SingleChildScrollView(\n{pad}  child: {inner},\n{pad})\n"
        ))
    } else {
        Ok(core)
    }
}

/// #13010: does this `HostDialog` node lower to a real native dialog on
/// the Flutter backend, or does it still fall back to the zero-size
/// placeholder? `modal: false` is the one case still unimplemented --
/// a Flutter dialog route is inherently modal (a full-screen barrier +
/// route), with no vanilla-Flutter equivalent to SwiftUI's `.popover`/
/// Qt's non-modal `Popup` short of a custom `Overlay`, which is out of
/// scope here. `modal: true` (the default, and the only value the
/// toolkit's own `Modal` component ever authors) gets a real dialog.
pub fn host_dialog_has_native_semantics(node: &LayoutNode) -> bool {
    !matches!(find_keyword_prop(node, "modal"), Some("false"))
}

/// `HostDialog` -> a declaratively triggered `DialogRoute` push,
/// wrapped in the shared `_MosaicDialogHost` `StatefulWidget` (emitted
/// once per file, see [`emit_dialog_helper`]). Pushing a route
/// is an imperative call, not a widget that sits in the tree the way
/// SwiftUI's `.sheet` modifier or Compose's conditional composition
/// does -- `_MosaicDialogHost` bridges the two: it watches its `open`
/// property and pushes or removes its route from lifecycle
/// callbacks so the rest of this emitter can still treat `HostDialog`
/// as an ordinary declarative tree node.
///
/// `modal: false` is not implemented (see
/// [`host_dialog_has_native_semantics`]) -- it keeps the previous
/// zero-size placeholder rather than emitting a wrong-shaped dialog.
///
/// ## Property handling
///
/// | Moslayout prop        | Flutter                                          |
/// |---|---|
/// | `open: slot: x`       | `_MosaicDialogHost.open: x`                      |
/// | `title: "..."` / slot | `AlertDialog(title: Text(...))`                  |
/// | `dismiss-on-backdrop: false` | `barrierDismissible: false`               |
/// | `onClose: emit: onX`  | `onClose: () { dispatch(XEventX()); }`           |
/// | children              | `AlertDialog(content: ...)`                      |
///
/// ## Generated shape
///
/// ```dart
/// _MosaicDialogHost(
///   open: open,
///   onClose: () { dispatch(const XEventClose()); },
///   builder: (context) => AlertDialog(
///     title: Text(title),
///     content: Column(children: [ ... ]),
///   ),
/// )
/// ```
fn emit_host_dialog(
    node: &LayoutNode,
    indent: usize,
    part_styles: &HashMap<String, String>,
    component: &str,
    emits: &[EmitDecl],
    ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let inner_pad = " ".repeat(indent + 2);
    let body_pad = " ".repeat(indent + 4);

    if !host_dialog_has_native_semantics(node) {
        return Ok(format!(
            "{pad}const SizedBox.shrink() /* TODO: HostDialog non-modal (modal: false) is not yet implemented */\n"
        ));
    }

    // `open: slot: x` -> the bare identifier. Unbound falls back to a
    // literal `false` so the file still type-checks (matches the
    // XAML/SwiftUI backends' identical fallback for an unbound open).
    let open_expr: String = match find_slot_ref_prop(node, "open") {
        Some(slot) => {
            let camel = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&camel)?;
            camel
        }
        None => "false".to_string(),
    };

    // `dismiss-on-backdrop: false` -> `barrierDismissible: false`.
    // Anything else (including unset) keeps Flutter's own default of
    // `true`, so no attribute is emitted at all.
    let barrier_dismissible_attr = if matches!(
        find_keyword_prop(node, "dismiss-on-backdrop"),
        Some("false")
    ) {
        format!("{inner_pad}barrierDismissible: false,\n")
    } else {
        String::new()
    };

    // `onClose: emit: onX` -> dispatch closure. Optional: a dialog
    // with no onClose still opens and closes (backdrop-dismissible by
    // default), it just doesn't notify the host.
    let on_close_attr = match find_emit_ref_prop(node, "onClose") {
        Some(emit_name) => {
            let case_name = pascalize(&strip_on_prefix(emit_name));
            validate_emit_name(&case_name)?;
            format!(
                "{inner_pad}onClose: () {{ dispatch(const {component}Event{case_name}()); }},\n"
            )
        }
        None => String::new(),
    };

    // `title: "..."` / `title: slot: x` -> `AlertDialog(title: Text(...))`.
    let title_attr = match find_string_prop(node, "title") {
        Some(literal) => format!(
            "{body_pad}title: Text(\"{}\"),\n",
            escape_dart_string(literal)
        ),
        None => match find_slot_ref_prop(node, "title") {
            Some(slot) => {
                let camel = to_camel_case_first_lower(slot);
                validate_slot_or_field_name(&camel)?;
                format!("{body_pad}title: Text({camel}),\n")
            }
            None => String::new(),
        },
    };

    // Children become the dialog's `content`. Same single-vs-multi
    // shape as `emit_host_scroll`: a lone child is passed directly,
    // several are wrapped in a `Column` via the paired walker (so an
    // `If`/`Else` sibling pair inside the dialog body is handled).
    let content_attr = if node.children.is_empty() {
        String::new()
    } else if node.children.len() == 1 {
        let child = emit_widget_tree(
            &node.children[0],
            indent + 6,
            part_styles,
            component,
            emits,
            ctx,
        )?;
        let child = child.trim_end_matches('\n');
        format!("{body_pad}content: {child},\n")
    } else {
        let children_pad = " ".repeat(indent + 8);
        let children = emit_paired_children(
            &node.children,
            indent + 8,
            part_styles,
            component,
            emits,
            ctx,
        )?;
        format!(
            "{body_pad}content: Column(\n{children_pad}mainAxisSize: MainAxisSize.min,\n{children_pad}children: [\n{children}{children_pad}],\n{body_pad}),\n"
        )
    };

    Ok(format!(
        "{pad}_MosaicDialogHost(\n{inner_pad}open: {open_expr},\n{barrier_dismissible_attr}{on_close_attr}{inner_pad}builder: (context) => AlertDialog(\n{title_attr}{content_attr}{inner_pad}),\n{pad})\n"
    ))
}

/// Shared `StatefulWidget` bridging a declarative `open: bool` to
/// Flutter's imperative `Navigator` API (UI29-1 §3.3). Emitted once per
/// file (gated on `uses_dialog`, mirroring [`emit_drag_helpers`]'s
/// `uses_drag` gate), reused by every `HostDialog` in that file.
///
/// - `open` is true (first build, or a false -> true change): pushes a
///   `DialogRoute` on the root navigator after the frame -- a route needs
///   a `BuildContext` already in the tree, so pushing synchronously from
///   `initState`/`didUpdateWidget` would race the current build. `_route`
///   is set as the push happens, so however many rebuilds schedule an
///   open before the frame, only one dialog is pushed.
/// - `open` flips true -> false while the dialog is showing (the host
///   closed it through its own slot): after the frame, removes *this*
///   route -- popped,
///   with its exit animation, when it is on top; taken out from under
///   anything pushed above it otherwise, rather than popping that.
/// - Either way it closes, `onClose` fires exactly once per open, and
///   never for a component that has left the tree; a component that
///   leaves with its dialog showing takes the dialog with it.
///
/// Not `showDialog`: that goes through `showRawDialog`, which can open a
/// dialog as a window of its own and so reaches Flutter's desktop
/// windowing code, whose macOS FFI structs abort the AOT snapshotter
/// ("Class with illegal cid") -- an app carrying the call fails every
/// macOS release build. The route is what `showDialog` pushes when
/// windowing is off, with the same barrier colour and focus traversal.
///
/// Truth table for a close (`_route` is this host's route, if pushed):
///
/// | how it closes            | route on top? | what happens                  |
/// |--------------------------|---------------|-------------------------------|
/// | barrier, Escape, `pop`   | yes           | push's future -> `_closed`    |
/// | host sets `open: false`  | yes           | after the frame: `pop` -> push's future |
/// | host sets `open: false`  | no            | after the frame: `removeRoute` -> `_closed` |
/// | component disposed       | either        | removed after the frame; no `onClose` |
///
/// Public so `tests/flutter_dialog_host.rs` can drive exactly this text
/// with Flutter's widget tester.
pub fn emit_dialog_helper() -> String {
    r#"class _MosaicDialogHost extends StatefulWidget {
  final bool open;
  final bool barrierDismissible;
  final WidgetBuilder builder;
  final VoidCallback? onClose;
  const _MosaicDialogHost({
    required this.open,
    required this.builder,
    this.barrierDismissible = true,
    this.onClose,
  });
  @override
  State<_MosaicDialogHost> createState() => _MosaicDialogHostState();
}

class _MosaicDialogHostState extends State<_MosaicDialogHost> {
  // The route this host pushed, from the push until it closes.
  DialogRoute<void>? _route;

  @override
  void initState() {
    super.initState();
    if (widget.open) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _open());
    }
  }

  @override
  void didUpdateWidget(covariant _MosaicDialogHost oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.open && _route == null) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _open());
    } else if (!widget.open && _route != null) {
      // After the frame too: changing the navigator's routes from inside
      // this build would rebuild widgets the framework is building.
      WidgetsBinding.instance.addPostFrameCallback((_) => _close());
    }
  }

  void _open() {
    // Re-checked after the frame: the host may have closed again, left
    // the tree, or already pushed.
    if (!mounted || !widget.open || _route != null) return;
    final route = DialogRoute<void>(
      context: context,
      barrierDismissible: widget.barrierDismissible,
      barrierColor: DialogTheme.of(context).barrierColor ??
          Theme.of(context).dialogTheme.barrierColor ??
          Colors.black54,
      traversalEdgeBehavior: TraversalEdgeBehavior.closedLoop,
      builder: widget.builder,
    );
    _route = route;
    Navigator.of(context, rootNavigator: true)
        .push<void>(route)
        .then((_) => _closed(route));
  }

  void _close() {
    final route = _route;
    // Re-checked after the frame: the host may have reopened it.
    if (!mounted || widget.open || route == null || !route.isActive) return;
    if (route.isCurrent) {
      route.navigator!.pop();
    } else {
      route.navigator!.removeRoute(route);
      _closed(route);
    }
  }

  void _closed(DialogRoute<void> route) {
    if (!identical(_route, route)) return;
    _route = null;
    if (mounted) widget.onClose?.call();
  }

  @override
  void dispose() {
    final route = _route;
    _route = null;
    if (route != null) {
      // Not from inside the tree's teardown: the navigator may be
      // rebuilding too.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (route.isActive) route.navigator?.removeRoute(route);
      });
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => const SizedBox.shrink();
}
"#
    .to_string()
}

/// `HostDraggable` and `HostDropTarget` lower through a small generated
/// runtime that keeps native pointer drag/drop and the keyboard interaction
/// on one payload path. The surrounding `_MosaicDragScope` is mounted once
/// per generated component instance by `emit_widget_class`.
fn emit_host_draggable(
    node: &LayoutNode,
    indent: usize,
    part_styles: &HashMap<String, String>,
    component: &str,
    emits: &[EmitDecl],
    ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let key = drag_text_prop_expression(node, "drag-key", "")?;
    let kind = drag_text_prop_expression(node, "drag-kind", "")?;
    let label = drag_text_prop_expression(node, "drag-label", &key)?;
    let disabled = bool_prop_expression(node, "drag-disabled")?
        .or(bool_prop_expression(node, "disabled")?)
        .unwrap_or_else(|| "false".to_string());
    let child = emit_container(
        node,
        "Container",
        indent + 4,
        part_styles,
        component,
        emits,
        ctx,
    )?;

    let mut callbacks = String::new();
    if let Some(call) = drag_event_dispatch(
        node,
        "onDragStart",
        component,
        emits,
        &[("key", &key), ("kind", &kind)],
    )? {
        writeln!(callbacks, "{pad}  onDragStart: () {{ {call}; }},").unwrap();
    }
    if let Some(call) = drag_event_dispatch(
        node,
        "onDragEnd",
        component,
        emits,
        &[("key", &key), ("kind", &kind), ("dropped", "dropped")],
    )? {
        writeln!(callbacks, "{pad}  onDragEnd: (dropped) {{ {call}; }},").unwrap();
    }

    Ok(format!(
        "{pad}_MosaicDraggable(\n\
         {pad}  data: _MosaicDragData(key: {key}, kind: {kind}, label: {label}),\n\
         {pad}  disabled: {disabled},\n\
         {callbacks}\
         {pad}  child:\n{child}\
         {pad})\n"
    ))
}

fn emit_host_drop_target(
    node: &LayoutNode,
    indent: usize,
    part_styles: &HashMap<String, String>,
    component: &str,
    emits: &[EmitDecl],
    ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let target_key = drag_text_prop_expression(node, "drop-key", "")?;
    let disabled = bool_prop_expression(node, "drop-disabled")?
        .or(bool_prop_expression(node, "disabled")?)
        .unwrap_or_else(|| "false".to_string());
    let accepts = drag_accepts_expression(node)?;
    let child = emit_container(
        node,
        "Container",
        indent + 4,
        part_styles,
        component,
        emits,
        ctx,
    )?;

    let enter_values = [("key", "data.key"), ("kind", "data.kind")];
    let hover_values = [
        ("key", "data.key"),
        ("kind", "data.kind"),
        ("targetKey", target_key.as_str()),
        ("position", "position"),
    ];
    let mut callbacks = String::new();
    for (prop, callback, values) in [
        (
            "onDragEnter",
            "onDragEnter: (data)",
            enter_values.as_slice(),
        ),
        (
            "onDragLeave",
            "onDragLeave: (data)",
            enter_values.as_slice(),
        ),
        (
            "onDropHover",
            "onDropHover: (data, position)",
            hover_values.as_slice(),
        ),
        (
            "onDrop",
            "onDrop: (data, position)",
            hover_values.as_slice(),
        ),
    ] {
        if let Some(call) = drag_event_dispatch(node, prop, component, emits, values)? {
            writeln!(callbacks, "{pad}  {callback} {{ {call}; }},").unwrap();
        }
    }

    let accepts_arg = accepts
        .map(|value| format!("{pad}  acceptsKinds: {value},\n"))
        .unwrap_or_default();
    Ok(format!(
        "{pad}_MosaicDropTarget(\n\
         {pad}  targetKey: {target_key},\n\
         {pad}  disabled: {disabled},\n\
         {accepts_arg}\
         {callbacks}\
         {pad}  child:\n{child}\
         {pad})\n"
    ))
}

fn drag_text_prop_expression(
    node: &LayoutNode,
    name: &str,
    fallback: &str,
) -> Result<String, PipelineEmitError> {
    let value = match find_prop_value(node, name) {
        Some(LayoutPropValue::String(value)) => {
            format!("\"{}\"", escape_dart_string(value))
        }
        Some(LayoutPropValue::SlotRef(slot)) | Some(LayoutPropValue::Keyword(slot)) => {
            let field = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&field)?;
            format!("{field}.toString()")
        }
        Some(LayoutPropValue::Expr(expression)) => {
            format!("({}).toString()", expression.trim())
        }
        Some(LayoutPropValue::Number(number)) => format!("\"{number}\""),
        Some(LayoutPropValue::EmitRef(_)) | None => {
            if fallback.starts_with('"') || fallback.ends_with(".toString()") {
                fallback.to_string()
            } else {
                format!("\"{}\"", escape_dart_string(fallback))
            }
        }
    };
    Ok(value)
}

fn drag_accepts_expression(node: &LayoutNode) -> Result<Option<String>, PipelineEmitError> {
    let Some(value) = find_prop_value(node, "accepts") else {
        // Historical Mosaic layouts omitted `accepts`; preserve that useful
        // accept-all behavior. An explicitly authored empty list remains an
        // empty list and accepts nothing, as UI35 specifies.
        return Ok(None);
    };
    let expression = match value {
        LayoutPropValue::String(kind) => {
            format!("const <String>[\"{}\"]", escape_dart_string(kind))
        }
        LayoutPropValue::SlotRef(slot) | LayoutPropValue::Keyword(slot) => {
            let field = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&field)?;
            field
        }
        LayoutPropValue::Expr(expression) => {
            format!("List<String>.from(({}) as Iterable)", expression.trim())
        }
        LayoutPropValue::Number(_) | LayoutPropValue::EmitRef(_) => "const <String>[]".to_string(),
    };
    Ok(Some(expression))
}

fn drag_event_dispatch(
    node: &LayoutNode,
    prop: &str,
    component: &str,
    emits: &[EmitDecl],
    values: &[(&str, &str)],
) -> Result<Option<String>, PipelineEmitError> {
    let Some(emit_name) = find_emit_ref_prop(node, prop) else {
        return Ok(None);
    };
    let case = pascalize(&strip_on_prefix(emit_name));
    validate_emit_name(&case)?;
    let Some(emit) = emits.iter().find(|emit| emit.name == emit_name) else {
        return Ok(Some(format!("dispatch({component}Event{case}())")));
    };
    let args = emit
        .params
        .iter()
        .map(|param| {
            let field = to_camel_case_first_lower(&param.name);
            validate_slot_or_field_name(&field)?;
            let expression = values
                .iter()
                .find_map(|(name, value)| (*name == field).then_some(*value))
                .map(ToString::to_string)
                .unwrap_or_else(|| match &param.r#type {
                    EmitPayloadType::Text | EmitPayloadType::Color => "\"\"".to_string(),
                    EmitPayloadType::Number => "0".to_string(),
                    EmitPayloadType::Bool => "false".to_string(),
                    EmitPayloadType::Component(_) => "throw UnimplementedError()".to_string(),
                });
            Ok(format!("{field}: {expression}"))
        })
        .collect::<Result<Vec<_>, PipelineEmitError>>()?
        .join(", ");
    Ok(Some(format!("dispatch({component}Event{case}({args}))")))
}

fn emit_native_data_table(
    shape: FlutterDataTableShape<'_>,
    indent: usize,
    part_styles: &HashMap<String, String>,
    component: &str,
    emits: &[EmitDecl],
    ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let field_pad = " ".repeat(indent + 2);
    let closure_pad = " ".repeat(indent + 4);
    let binding_pad = " ".repeat(indent + 6);
    let return_pad = " ".repeat(indent + 6);

    let header_collection = for_collection_expr(shape.header_cells);
    let header_item = find_keyword_prop(shape.header_cells, "as")
        .map(to_camel_case_first_lower)
        .unwrap_or_else(|| "item".to_string());
    let header_index =
        find_keyword_prop(shape.header_cells, "index").map(to_camel_case_first_lower);
    let header_ctx = TableCtx {
        cell_index: header_index
            .as_deref()
            .filter(|_| ctx.column_widths_slot.is_some()),
        for_item: Some(header_item.as_str()),
        for_index: header_index.as_deref().or(ctx.for_index),
        direct_row_child: false,
        ..ctx
    };
    let header_widget = for_body_widget(
        shape.header_cells,
        indent + 8,
        part_styles,
        component,
        emits,
        header_ctx,
    )?;
    let header_widget = header_widget.trim();

    let row_collection = for_collection_expr(shape.body_rows);
    let row_item = find_keyword_prop(shape.body_rows, "as")
        .map(to_camel_case_first_lower)
        .unwrap_or_else(|| "item".to_string());
    let row_index = find_keyword_prop(shape.body_rows, "index").map(to_camel_case_first_lower);
    let cell_collection = for_collection_expr(shape.body_cells);
    let cell_item = find_keyword_prop(shape.body_cells, "as")
        .map(to_camel_case_first_lower)
        .unwrap_or_else(|| "item".to_string());
    let cell_index = find_keyword_prop(shape.body_cells, "index").map(to_camel_case_first_lower);
    let cell_ctx = TableCtx {
        cell_index: cell_index
            .as_deref()
            .filter(|_| ctx.column_widths_slot.is_some()),
        for_item: Some(cell_item.as_str()),
        for_index: cell_index
            .as_deref()
            .or(row_index.as_deref())
            .or(ctx.for_index),
        direct_row_child: false,
        ..ctx
    };
    let cell_widget = for_body_widget(
        shape.body_cells,
        indent + 12,
        part_styles,
        component,
        emits,
        cell_ctx,
    )?;
    let cell_widget = cell_widget.trim();

    let mut out = String::new();
    writeln!(
        out,
        "{pad}(({header_collection}).isEmpty ? const SizedBox.shrink() : DataTable("
    )
    .unwrap();
    match header_index
        .as_deref()
        .filter(|index| dart_source_references_identifier(header_widget, index))
    {
        Some(index) => {
            writeln!(
                out,
                "{field_pad}columns: {header_collection}.asMap().entries.map((mosaicColumnEntry) {{"
            )
            .unwrap();
            writeln!(out, "{binding_pad}final {index} = mosaicColumnEntry.key;").unwrap();
            writeln!(
                out,
                "{binding_pad}final {header_item} = mosaicColumnEntry.value;"
            )
            .unwrap();
            writeln!(
                out,
                "{return_pad}return DataColumn(label: {header_widget});"
            )
            .unwrap();
            writeln!(out, "{closure_pad}}}).toList(),").unwrap();
        }
        None => {
            writeln!(
                out,
                "{field_pad}columns: {header_collection}.map(({header_item}) => DataColumn(label: {header_widget})).toList(),"
            )
            .unwrap();
        }
    }

    match row_index {
        Some(index) => {
            writeln!(
                out,
                "{field_pad}rows: {row_collection}.asMap().entries.map((mosaicRowEntry) {{"
            )
            .unwrap();
            writeln!(out, "{binding_pad}final {index} = mosaicRowEntry.key;").unwrap();
            writeln!(out, "{binding_pad}final {row_item} = mosaicRowEntry.value;").unwrap();
            writeln!(out, "{return_pad}return DataRow(").unwrap();
            writeln!(out, "{return_pad}  key: ValueKey({index}),").unwrap();
        }
        None => {
            writeln!(out, "{field_pad}rows: {row_collection}.map(({row_item}) {{").unwrap();
            writeln!(out, "{return_pad}return DataRow(").unwrap();
        }
    }

    match cell_index
        .as_deref()
        .filter(|index| dart_source_references_identifier(cell_widget, index))
    {
        Some(index) => {
            writeln!(
                out,
                "{return_pad}  cells: {cell_collection}.asMap().entries.map((mosaicCellEntry) {{"
            )
            .unwrap();
            writeln!(out, "{return_pad}    final {index} = mosaicCellEntry.key;").unwrap();
            writeln!(
                out,
                "{return_pad}    final {cell_item} = mosaicCellEntry.value;"
            )
            .unwrap();
            writeln!(out, "{return_pad}    return DataCell({cell_widget});").unwrap();
            writeln!(out, "{return_pad}  }}).toList(),").unwrap();
        }
        None => {
            writeln!(
                out,
                "{return_pad}  cells: {cell_collection}.map(({cell_item}) => DataCell({cell_widget})).toList(),"
            )
            .unwrap();
        }
    }
    writeln!(out, "{return_pad});").unwrap();
    writeln!(out, "{closure_pad}}}).toList(),").unwrap();
    writeln!(out, "{pad}))").unwrap();
    Ok(out)
}

/// `HostTable` lowers the canonical UI31/Grid structure to Flutter's native
/// `DataTable`. Other shapes keep the visual fallback and remain degradations
/// in the native-complete report.
///
/// UI31 §3.2 RTL contract — when authored with a `dir:` prop, the
/// `DataTable` is wrapped in `Directionality(textDirection: ...,
/// child: ...)`. Flutter's directionality is enum-typed
/// (`TextDirection.ltr` / `TextDirection.rtl`) and *cannot* be a
/// dynamic string, so the lowering has three shapes:
///
/// | Source                 | Emits                                                              |
/// |------------------------|--------------------------------------------------------------------|
/// | `dir: ltr`             | `Directionality(textDirection: TextDirection.ltr, child: …)`       |
/// | `dir: rtl`             | `Directionality(textDirection: TextDirection.rtl, child: …)`       |
/// | `dir: auto`            | (no wrap — Flutter has no auto; inherit ambient `Directionality`)  |
/// | `dir: slot: layoutDir` | `Directionality(textDirection: layoutDir, child: …)` — slot is a   |
/// |                        | Dart expression that must evaluate to `TextDirection`              |
/// | unknown keyword        | (no wrap — drops silently per the allow-list security gate)        |
///
/// The allow-list (`ltr` / `rtl` / `auto`) is the security gate: an
/// attacker-controlled keyword can't sneak a `child: pwn()` payload
/// into the generated source because it never reaches the format
/// string. Slot refs go through `is_safe_dart_identifier` so they
/// can't either.
fn emit_host_table(
    node: &LayoutNode,
    indent: usize,
    part_styles: &HashMap<String, String>,
    component: &str,
    emits: &[EmitDecl],
    parent_ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);

    // Discover the column-widths slot from the `HostTableColGroup >
    // For (each: slot: …) { Col }` shape and thread it down so each
    // cell `Container` renders at a stable column width
    // (`columnWidths[<idx>]`). `None` → cells size to content (the
    // pre-fix behaviour); other backends thread the same fact.
    let column_widths_slot = extract_column_widths_slot(node);

    // The HostTable's own (`sheet`) part carries the inherited text
    // colour + monospace font. Thread them so cells / header-cells fall
    // back to the sheet's `color` / `font-family` / `font-size` rather
    // than `null` (which would inherit whatever the ambient theme says).
    let sheet_style = node
        .part_name
        .as_deref()
        .and_then(|p| part_styles.get(p).map(String::as_str))
        .map(parse_style_props)
        .unwrap_or_default();
    let sheet_text_color = style_prop(&sheet_style, "color").and_then(|v| css_color_to_dart(v));
    let sheet_font_family = style_prop(&sheet_style, "font-family").cloned();
    let sheet_font_size = style_prop(&sheet_style, "font-size").map(|v| parse_pixel_value(v));
    let table_font_size = font_size_expression(node)?;

    let ctx = TableCtx {
        column_widths_slot: column_widths_slot.as_deref(),
        cell_index: parent_ctx.cell_index,
        for_item: parent_ctx.for_item,
        for_index: parent_ctx.for_index,
        inherited_text_style: None,
        sheet_text_color: sheet_text_color.as_deref(),
        sheet_font_family: sheet_font_family.as_deref(),
        sheet_font_size: sheet_font_size.as_deref(),
        table_font_size: table_font_size.as_deref().or(parent_ctx.table_font_size),
        direct_row_child: false,
        direct_row_accepts_flex: false,
        fill_width_owned_by_parent: false,
        direct_wrap_child: false,
        direct_column_child: false,
        direct_column_accepts_flex: false,
        // The root gets the window's width.
        width_bounded: true,
        height_bounded: parent_ctx.height_bounded,
        direct_stack_child: false,
        radio_group_members: parent_ctx.radio_group_members,
        // A table inside a split is still inside it (#15851).
        duplicating_split_depth: parent_ctx.duplicating_split_depth,
    };

    let table_body = if let Some(shape) = flutter_data_table_shape(node) {
        emit_native_data_table(shape, 0, part_styles, component, emits, ctx)?
            .trim()
            .to_string()
    } else {
        let body_inner = if node.children.is_empty() {
            format!("{}const SizedBox.shrink()\n", " ".repeat(indent + 2))
        } else {
            emit_paired_children(
                &node.children,
                indent + 4,
                part_styles,
                component,
                emits,
                ctx,
            )?
        };
        format!(
            "Column(\n{p}children: [\n{body}{p}],\n{pad})",
            p = " ".repeat(indent + 2),
            body = body_inner,
            pad = pad,
        )
    };
    let table_body = table_body.as_str();

    // Resolve the directionality expression. `None` means: do not
    // wrap (either no `dir` prop, or `dir: auto`, or unknown keyword).
    let dir_expr: Option<String> = if let Some(slot) = find_slot_ref_prop(node, "dir") {
        let camel = to_camel_case_first_lower(slot);
        if is_safe_dart_identifier(&camel) {
            Some(camel)
        } else {
            None
        }
    } else if let Some(kw) = find_keyword_prop(node, "dir") {
        match kw {
            "ltr" => Some("TextDirection.ltr".to_string()),
            "rtl" => Some("TextDirection.rtl".to_string()),
            // `auto` is the spec-mandated keyword for "let the host
            // decide". Flutter has no enum value for it — the right
            // behaviour is to NOT wrap so the ambient Directionality
            // (from `MaterialApp` / explicit ancestors) flows through.
            "auto" => None,
            _ => None,
        }
    } else {
        None
    };

    if let Some(dir) = dir_expr {
        let inner = " ".repeat(indent + 2);
        return Ok(format!(
            "{pad}Directionality(\n\
             {inner}textDirection: {dir},\n\
             {inner}child: {table_body},\n\
             {pad})\n"
        ));
    }

    Ok(format!("{pad}{table_body}\n"))
}

// =====================================================================
// UI29-4 host primitives
//
// Three primitives promoted in UI29-4 (kernel positions 19/20/21):
//
// - `HostLink`        → `InkWell` wrapping `Text`. Flutter has no
//                       built-in URL launcher; the standard idiom is
//                       the `url_launcher` package's `launchUrl(...)`.
//                       We emit an `InkWell(onTap: () { /* TODO:
//                       launchUrl */ }, child: Text(...))` so the
//                       widget renders + responds to taps today; the
//                       host wires `launchUrl` in. When `external:
//                       false` is set, no URL-launch comment is
//                       emitted — the host is expected to handle
//                       routing via the `onActivate` dispatch.
// - `HostTooltip`     → `Tooltip(message:, child:)`. Flutter's
//                       built-in tooltip widget handles hover (web /
//                       desktop) + long-press (mobile) automatically.
// - `HostNumberInput` → `TextField(keyboardType: TextInputType.number,
//                       ...)`. The `inputFormatters` list with
//                       `FilteringTextInputFormatter.digitsOnly` is
//                       skipped in v1 because it bans the decimal
//                       point — authors who want integer-only entry
//                       can wrap the generated widget; the default
//                       allows decimals (matching the spec's
//                       `step: 0.01` default-for-decimal note).
// =====================================================================

/// `HostLink` (kernel primitive #19, UI29-4) → `InkWell` wrapping a
/// `Text`. Material's `InkWell` gives a tap ripple + hover cursor on
/// desktop/web, the closest stock-Flutter analogue of a hyperlink.
///
/// Actual URL launching requires the `url_launcher` package, which is
/// not a Flutter SDK dependency. To keep this emitter zero-deps, we
/// emit a `/* TODO: launchUrl */` comment in the `onTap` callback;
/// hosts wire `launchUrl(Uri.parse(href))` (or their preferred router
/// for `external: false`) by importing the package. The text and the
/// `onActivate` dispatch (if bound) are wired today.
///
/// ## Security
///
/// Both `href` and `label` are escaped through `escape_dart_string`
/// (handles `\`, `"`, `$` — the latter critical because Dart
/// interpolates `$ident` inside double-quoted strings). The
/// `external` and `target` keywords are validated to a small allow-
/// list before being interpolated into comments, so a malicious
/// keyword like `false*/dispatch(evil())/*` can't terminate the
/// `/* ... */` block-comment early.
/// #13052: does `href` carry an explicit URI scheme outside the
/// `http`/`https`/`mailto` allowlist? A relative reference (no scheme
/// at all -- `"#"`, `"/about"`) returns `false`. Only a *present,
/// disallowed* scheme (`javascript:`, `data:`, `intent:`, a custom
/// protocol handler, ...) returns `true`. A colon appearing after a
/// `/`, `?`, or `#` is data, not a scheme separator.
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

fn emit_host_link(
    node: &LayoutNode,
    indent: usize,
    component: &str,
    emits: &[EmitDecl],
    ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);

    // external — keyword allow-list. Defaults to `true` (open in OS
    // browser via url_launcher). `false` means in-app routing; host
    // handles via onActivate, no `launchUrl` comment is emitted.
    let external = find_keyword_prop(node, "external")
        .map(|v| !matches!(v, "false")) // anything other than "false" → true
        .unwrap_or(true);

    // href — slot ref takes priority over literal (slot refs are
    // identifiers we validated upstream; literals get escape_dart_string).
    // #13052: reject a literal that carries an explicit disallowed
    // scheme when `external` can reach the eventual `launchUrl` call
    // -- no escaping makes an unsafe scheme safe. `external: false`
    // never reaches that call (dispatch-only), so a routing
    // placeholder like `href: "#"` stays valid there.
    let href_expr: String = if let Some(slot) = find_slot_ref_prop(node, "href") {
        let camel = to_camel_case_first_lower(slot);
        validate_slot_or_field_name(&camel)?;
        camel
    } else if let Some(s) = find_string_prop(node, "href") {
        if external && has_disallowed_uri_scheme(s) {
            return Err(PipelineEmitError::UnsafeUriScheme(s.to_string()));
        }
        format!("\"{}\"", escape_dart_string(s))
    } else {
        "\"\"".to_string()
    };

    // label — same slot-ref-first preference.
    let label_expr: String = if let Some(s) = find_string_prop(node, "label") {
        format!("Text(\"{}\")", escape_dart_string(s))
    } else if let Some(slot) = find_slot_ref_prop(node, "label") {
        let camel = to_camel_case_first_lower(slot);
        validate_slot_or_field_name(&camel)?;
        format!("Text({camel})")
    } else if let Some(keyword) = find_keyword_prop(node, "label") {
        let camel = to_camel_case_first_lower(keyword);
        validate_slot_or_field_name(&camel)?;
        format!("Text({camel})")
    } else {
        "Text(\"\")".to_string()
    };

    // target — keyword allow-list (defensive). Maps to comment-only
    // hint today; Flutter's url_launcher mode is host-controlled.
    let target = match find_keyword_prop(node, "target").unwrap_or("same") {
        "same" | "new-tab" | "parent" | "top" => {
            find_keyword_prop(node, "target").unwrap_or("same")
        }
        _ => "same",
    };

    // Sanitize href for use inside a `/* ... */` block comment.
    //
    // SECURITY: Dart's block-comment tokenizer is greedy and does NOT
    // respect string-literal quotes inside the comment — the first
    // `*/` terminates the comment regardless. So an href like
    // `x*/Future.delayed(...);/*` wrapped in `"..."` and spliced into
    // `/* TODO: launchUrl(Uri.parse("x*/Future...;/*")) */` would let
    // the injected code run inside the onTap closure.
    //
    // `escape_dart_string` (which produced `href_expr`) does NOT
    // escape `*/` because that sequence is not a Dart string-escape
    // concern. Here we additionally replace `*/` with `*/` —
    // inside a Dart string literal, `/` decodes to `/`, so the
    // runtime URL is unchanged, but the comment-terminator sequence
    // is broken at the source level. Regression test:
    // `host_link_with_comment_terminator_in_href_is_neutralised`.
    let href_in_comment = href_expr.replace("*/", "*\\u002f");

    // onActivate dispatch (optional).  Real call now that
    // `component` is threaded down: the host receives the resolved
    // href in the dispatched event.  Sealed-class hierarchy at the
    // top of the generated file already declares the
    // `<Component>Event<Case>({required String href})` constructor.
    let on_activate_call: Option<String> =
        if let Some(emit_name) = find_emit_ref_prop(node, "onActivate") {
            let case = pascalize(&strip_on_prefix(emit_name));
            validate_emit_name(&case)?;
            let args = emits
                .iter()
                .find(|emit| emit.name == *emit_name)
                .map(|emit| host_link_event_args(emit, &href_expr, ctx))
                .transpose()?
                .unwrap_or_default();
            Some(format!("dispatch({component}Event{case}({args}));"))
        } else {
            None
        };

    // Compose the onTap body. Two TODO comments in the external case
    // (url_launcher + dispatch), one in the internal case (dispatch
    // only). Both comments are block-style `/* ... */`; `href_in_comment`
    // has its `*/` sequences neutralised. The `target`/`external`
    // keywords passed through grammar-level validation upstream + an
    // allow-list above — no injection vector.
    let on_tap_body = match (external, on_activate_call.as_deref()) {
        (true, Some(call)) => format!(
            "() {{ /* TODO: launchUrl(Uri.parse({href_in_comment})) — target={target} */ {call} }}"
        ),
        (true, None) => format!(
            "() {{ /* TODO: launchUrl(Uri.parse({href_in_comment})) — target={target} */ }}"
        ),
        (false, Some(call)) => format!("() {{ {call} }}"),
        (false, None) => "() {}".to_string(),
    };

    Ok(format!(
        "{pad}InkWell(onTap: {on_tap_body}, child: {label_expr})\n"
    ))
}

fn host_link_event_args(
    emit: &EmitDecl,
    href_expr: &str,
    ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    emit.params
        .iter()
        .map(|param| {
            let field = to_camel_case_first_lower(&param.name);
            validate_slot_or_field_name(&field)?;
            let value = match &param.r#type {
                EmitPayloadType::Number => ctx.for_index.unwrap_or("0").to_string(),
                EmitPayloadType::Text | EmitPayloadType::Color => {
                    if field == "href" {
                        href_expr.to_string()
                    } else {
                        ctx.for_item.unwrap_or(href_expr).to_string()
                    }
                }
                EmitPayloadType::Bool => "false".to_string(),
                EmitPayloadType::Component(_) => "throw UnimplementedError()".to_string(),
            };
            Ok(format!("{field}: {value}"))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|parts| parts.join(", "))
}

/// `HostTooltip` (kernel primitive #20, UI29-4) → `Tooltip(message:,
/// child: )`. Flutter's built-in `Tooltip` handles hover (desktop /
/// web) and long-press (mobile) triggers, and renders above other
/// content via the overlay layer.
///
/// The single-child shape is enforced by the IR — the spec defines
/// HostTooltip's `target` as "the element the tooltip annotates,
/// passed as the single child of HostTooltip." We emit
/// `SizedBox.shrink()` when no child is present (degenerate case;
/// shouldn't happen if the .mil declared `target` as required).
///
/// ## Security
///
/// `text` is escaped through `escape_dart_string` before splicing
/// into the `"..."` literal. Slot-ref form passes a validated
/// identifier; no interpolation through unvalidated input is
/// possible.
fn emit_host_tooltip(
    node: &LayoutNode,
    indent: usize,
    part_styles: &HashMap<String, String>,
    component: &str,
    emits: &[EmitDecl],
    ctx: TableCtx,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let inner_pad = " ".repeat(indent + 2);

    // text — slot ref or literal. Slot ref bypasses escaping (it's an
    // identifier validated by validate_slot_or_field_name); literal
    // gets escape_dart_string.
    let message_expr: String = if let Some(slot) = find_slot_ref_prop(node, "text") {
        let camel = to_camel_case_first_lower(slot);
        validate_slot_or_field_name(&camel)?;
        camel
    } else if let Some(s) = find_string_prop(node, "text") {
        format!("\"{}\"", escape_dart_string(s))
    } else {
        "\"\"".to_string()
    };

    let child_src: String = if node.children.is_empty() {
        format!("{inner_pad}const SizedBox.shrink()\n")
    } else if node.children.len() == 1 {
        emit_widget_tree(
            &node.children[0],
            indent + 2,
            part_styles,
            component,
            emits,
            ctx,
        )?
    } else {
        // Multiple children — wrap in Column. Shouldn't happen for a
        // spec-conformant HostTooltip but we handle it defensively
        // (and through the paired walker so `If`/`Else` still fuses).
        let children = emit_paired_children(
            &node.children,
            indent + 6,
            part_styles,
            component,
            emits,
            ctx,
        )?;
        format!(
            "{inner_pad}Column(\n{inner_pad}  children: [\n{children}{inner_pad}  ],\n{inner_pad})\n"
        )
    };
    let child_src = child_src.trim_end_matches('\n');

    Ok(format!(
        "{pad}material.Tooltip(\n{inner_pad}message: {message_expr},\n{inner_pad}child: {child_src},\n{pad})\n"
    ))
}

/// `HostNumberInput` (kernel primitive #21, UI29-4) → `TextField`
/// with `keyboardType: TextInputType.number`. The mobile-keypad
/// surfacing is the primary win — on iOS/Android the numeric pad
/// pops up instead of the full text keyboard.
///
/// `min`/`max`/`step` are emitted as `/* min: N, max: N, step: N */`
/// hints today. Flutter's stock `TextField` has no built-in range
/// validation; a follow-up could wire `inputFormatters` with a
/// custom `TextInputFormatter` that clamps to range. The numeric
/// values come from the IR's `LayoutPropValue::Number(f64)` so
/// they're never user-controlled strings — no injection vector.
///
/// `onChange` dispatch matches the spec's "fires on commit (Enter
/// / blur)" semantics: we wire `onSubmitted` (Enter) rather than
/// `onChanged` (per-keystroke), because spec §3.3 explicitly
/// rejects per-keystroke dispatch for numeric fields ("12 while
/// typing 12.5 isn't a meaningful value").
fn emit_host_number_input(
    node: &LayoutNode,
    indent: usize,
    component: &str,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);

    // value — must be a slot ref (numeric input must have a host-owned
    // controller backing it). Literal value isn't a useful shape here;
    // we accept it but emit it as an initial-text string.
    let value_expr: String = if let Some(slot) = find_slot_ref_prop(node, "value") {
        let camel = to_camel_case_first_lower(slot);
        validate_slot_or_field_name(&camel)?;
        // `.toString()` because the slot is typed `double`/`number`
        // but TextEditingController wants a String.
        format!("{camel}.toString()")
    } else {
        "\"\"".to_string()
    };

    // min/max/step — numeric literals only. find_number_prop returns
    // f64 from LayoutPropValue::Number — never a string — so no
    // escaping is needed.
    let min_opt = find_number_prop(node, "min");
    let max_opt = find_number_prop(node, "max");
    let step_opt = find_number_prop(node, "step");

    // disabled — keyword: `true` means readOnly=true + enabled=false.
    let disabled = matches!(find_keyword_prop(node, "disabled"), Some("true"));

    // onChange dispatch — fires on commit (Enter/blur), not keystroke.
    // Real dispatch — `<Component>Event<Case>(value: parsed)` where
    // `parsed` is `double.tryParse(v) ?? 0` so the host always
    // receives a number even if the user typed gibberish.  The
    // sealed-class hierarchy that emit_widget_class generates
    // already declares the value-carrying constructor; this is the
    // call-site that the old TODO blocked.
    let on_submitted_arg: Option<String> = if let Some(emit_name) =
        find_emit_ref_prop(node, "onChange")
    {
        let case = pascalize(&strip_on_prefix(emit_name));
        validate_emit_name(&case)?;
        Some(format!(
            "onSubmitted: (v) {{ dispatch({component}Event{case}(value: double.tryParse(v) ?? 0)); }}"
        ))
    } else {
        None
    };

    // Build decoration. hintText if placeholder present -- a literal or a
    // bound value, through the same lowering as HostInput
    // (`host_input_hint_expr`; EM-14: this read literals only); helperText
    // carries the min/max/step hint comment (visible in dev; cleared
    // in production via a follow-up theme).
    let mut decoration_parts: Vec<String> = Vec::new();
    if let Some(hint) = host_input_hint_expr(node)? {
        decoration_parts.push(format!("hintText: {hint}"));
    }

    // Compose the range hint as a single comment so unit tests can
    // assert the values are present. Numeric values from the IR are
    // already-validated f64 — no injection possible.
    let range_hint: String = {
        let mut parts: Vec<String> = Vec::new();
        if let Some(n) = min_opt {
            parts.push(format!("min: {n}"));
        }
        if let Some(n) = max_opt {
            parts.push(format!("max: {n}"));
        }
        if let Some(n) = step_opt {
            parts.push(format!("step: {n}"));
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!(" /* {} */", parts.join(", "))
        }
    };

    let mut out = String::new();
    writeln!(out, "{pad}TextField(").unwrap();
    writeln!(
        out,
        "{pad}  keyboardType: TextInputType.number,{range_hint}"
    )
    .unwrap();
    writeln!(
        out,
        "{pad}  controller: TextEditingController(text: {value_expr}),"
    )
    .unwrap();
    if disabled {
        writeln!(out, "{pad}  enabled: false,").unwrap();
    }
    if !decoration_parts.is_empty() {
        writeln!(
            out,
            "{pad}  decoration: InputDecoration({}),",
            decoration_parts.join(", ")
        )
        .unwrap();
    }
    if let Some(arg) = on_submitted_arg {
        writeln!(out, "{pad}  {arg},").unwrap();
    }
    writeln!(out, "{pad})").unwrap();
    Ok(out)
}

// =====================================================================
// Style → Dart helpers
// =====================================================================

/// Build the per-part style map. Mirrors `mosaic-emit-react`'s
/// `build_part_style_map` — kebab part-name → joined `"key: value;
/// key: value"` string the widget builder can parse.
const SLOT_STATE_META_PREFIX: &str = "\0mosaic-slot-state\0";

/// Build the per-part style map plus ordered UI49 slot-state metadata.
/// Metadata uses NUL-delimited private keys, which cannot collide with a
/// source-level mosstyle part name. Each value stores the composite state key
/// followed by the Dart condition that activates it.
fn build_part_style_map(
    style: &StyleDef,
    slots: &[SlotDecl],
) -> Result<HashMap<String, String>, PipelineEmitError> {
    let mut map: HashMap<String, String> = HashMap::new();
    for part in &style.parts {
        map.insert(part.name.clone(), format_props(&part.base));
        // State blocks (`state selected { ... }`) are surfaced under a
        // composite key `{part}:{state}` so the cell-styling path can
        // look up `cell:selected` / `cell:editing` without having to
        // walk `style.parts` again.  Mirrors the React + SwiftUI
        // backends' `build_part_style_map` shape — same composite-key
        // convention, so the same `.msl` `state X { ... }` block drives
        // the per-cell highlight on every backend.
        for state in &part.states {
            let fragment = format_props(&state.props);
            if !fragment.is_empty() {
                map.insert(format!("{}:{}", part.name, state.state), fragment);
            }
        }

        let mut owned_index = 0usize;
        for slot in slots {
            let slot_ident = to_camel_case_first_lower(&slot.name);
            validate_slot_or_field_name(&slot_ident)?;
            for state in part
                .states
                .iter()
                .filter(|state| state.slot.as_deref() == Some(slot.name.as_str()))
            {
                let state_key = format!("{}:{}", part.name, state.state);
                if !map.contains_key(&state_key) {
                    continue;
                }
                let meta_key = format!("{SLOT_STATE_META_PREFIX}{}\0{owned_index}", part.name);
                // UI57 -- a bool slot activates by truthiness, using the
                // same helper the rest of the generated widget uses so a
                // dynamic host value coerces identically.
                let condition = if state.slot_is_bool {
                    format!("(_mosaicTruthy({slot_ident}))")
                } else {
                    format!("({slot_ident} == \"{}\")", escape_dart_string(&state.state))
                };
                map.insert(meta_key, format!("{state_key}\0{condition}"));
                owned_index += 1;
            }
        }
    }
    Ok(map)
}

/// Render a slice of style props as a joined `"key: value; key: value"`
/// string the widget builder can split + match on. `StyleProp.value` is
/// already a `String` in the IR — we don't need to re-format scalar /
/// keyword distinctions here. Shared by the base-part and
/// `state X { ... }` paths.
fn format_props(props: &[StyleProp]) -> String {
    let mut joined = String::new();
    for p in props {
        if !joined.is_empty() {
            joined.push_str("; ");
        }
        joined.push_str(&format!("{}: {}", p.name, p.value));
    }
    joined
}

// =====================================================================
// Type / name helpers (mirrors React backend's helpers)
// =====================================================================

/// Dart type name for a Mosaic slot type. Maps text→String,
/// number→double, bool→bool, image→String (URL or asset path),
/// list<T>→List<dart-type-of-T>, etc.
fn slot_type_to_dart(t: &SlotType) -> String {
    match t {
        SlotType::Text | SlotType::Image | SlotType::Color | SlotType::OneOf(_) => {
            "String".to_string()
        }
        SlotType::Number => "double".to_string(),
        SlotType::Bool => "bool".to_string(),
        SlotType::Node => "Widget".to_string(),
        SlotType::Component(name) => name.clone(),
        SlotType::List(inner) => format!("List<{}>", list_inner_to_dart(inner)),
    }
}

/// Dart type for an arbitrarily nested Mosaic list element.
fn list_inner_to_dart(inner: &ListInnerType) -> String {
    match inner {
        ListInnerType::Text | ListInnerType::Image | ListInnerType::Color => "String".to_string(),
        ListInnerType::Number => "double".to_string(),
        ListInnerType::Bool => "bool".to_string(),
        ListInnerType::Node => "Widget".to_string(),
        ListInnerType::Component(name) => name.clone(),
        ListInnerType::List(deeper) => format!("List<{}>", list_inner_to_dart(deeper)),
    }
}

/// Decoder expression used by strict runtime shells for nested JSON lists.
///
/// Dart's JSON decoder returns `List<dynamic>` at every level. An exact
/// `value is List<List<String>>` check therefore rejects a valid
/// `list<list<text>>` before the widget can render. These expressions rebuild
/// each level with its declared generic element type and retain an indexed
/// path for precise shape errors.
fn dart_list_value_decoder(inner: &ListInnerType) -> String {
    match inner {
        ListInnerType::Text | ListInnerType::Image | ListInnerType::Color => {
            "_mosaicDecodeString".to_string()
        }
        ListInnerType::Number => "_mosaicDecodeDouble".to_string(),
        ListInnerType::Bool => "_mosaicDecodeBoolean".to_string(),
        ListInnerType::Node => "_mosaicDecodeWidget".to_string(),
        ListInnerType::Component(name) => format!("_mosaicDecodeTyped<{name}>"),
        ListInnerType::List(deeper) => format!(
            "(value, path) => _mosaicDecodeList<{}>(value, path, {})",
            list_inner_to_dart(deeper),
            dart_list_value_decoder(deeper)
        ),
    }
}

/// Dart type for an emit payload type. The `Color` and `Component`
/// variants land as `String` (hex-string colour) and the component
/// type name respectively; downstream Dart code likely wants a
/// stronger type but this is a forward-compatible first cut.
fn payload_to_dart_type(t: &EmitPayloadType) -> String {
    match t {
        EmitPayloadType::Text => "String".to_string(),
        EmitPayloadType::Number => "num".to_string(),
        EmitPayloadType::Bool => "bool".to_string(),
        EmitPayloadType::Color => "String".to_string(),
        EmitPayloadType::Component(name) => name.clone(),
    }
}

/// Convert kebab-case to camelCase with the first letter lowered.
/// `display-name` → `displayName`. Same rule as React/SwiftUI/Qt.
fn to_camel_case_first_lower(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut upper_next = false;
    for (i, c) in s.chars().enumerate() {
        if c == '-' {
            upper_next = true;
            continue;
        }
        if i == 0 {
            out.push(c.to_ascii_lowercase());
        } else if upper_next {
            out.push(c.to_ascii_uppercase());
            upper_next = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// PascalCase a kebab-case identifier. `on-change` → `OnChange`.
fn pascalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut upper_next = true;
    for c in s.chars() {
        if c == '-' {
            upper_next = true;
            continue;
        }
        if upper_next {
            out.push(c.to_ascii_uppercase());
            upper_next = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// Strip the leading `on` (case-insensitive). `onChange` → `Change`,
/// `onTap` → `Tap`. Mirrors the React/Swift/Qt rule.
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

/// Reserved Dart keywords + a safety net of identifier-shape checks.
/// Slot / emit / payload names must match `[a-zA-Z_$][a-zA-Z0-9_$]*`
/// AND must not collide with any reserved word, or generated source
/// won't compile.
fn validate_slot_or_field_name(name: &str) -> Result<(), PipelineEmitError> {
    if is_safe_dart_identifier(name) {
        Ok(())
    } else {
        Err(PipelineEmitError::UnsafeSlotName(name.to_string()))
    }
}

fn validate_emit_name(name: &str) -> Result<(), PipelineEmitError> {
    if is_safe_dart_identifier(name) {
        Ok(())
    } else {
        Err(PipelineEmitError::UnsafeEmitName(name.to_string()))
    }
}

fn is_safe_dart_identifier(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    let mut chars = s.chars();
    let first = chars.next().unwrap();
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    for c in chars {
        if !(c.is_ascii_alphanumeric() || c == '_') {
            return false;
        }
    }
    // Reserved Dart keywords — keep this list short; we only need
    // the ones a kebab-case identifier could plausibly collide with.
    const RESERVED: &[&str] = &[
        "abstract",
        "as",
        "assert",
        "async",
        "await",
        "break",
        "case",
        "catch",
        "class",
        "const",
        "continue",
        "default",
        "do",
        "else",
        "enum",
        "extends",
        "extension",
        "false",
        "final",
        "finally",
        "for",
        "function",
        "get",
        "if",
        "implements",
        "import",
        "in",
        "interface",
        "is",
        "library",
        "mixin",
        "new",
        "null",
        "operator",
        "part",
        "rethrow",
        "return",
        "set",
        "static",
        "super",
        "switch",
        "sync",
        "this",
        "throw",
        "true",
        "try",
        "typedef",
        "var",
        "void",
        "while",
        "with",
        "yield",
    ];
    !RESERVED.contains(&s)
}

/// Sanitize a free-form string (e.g. an Icon source) to a safe Dart
/// identifier. Replaces non-alphanumeric chars with `_` and ensures
/// the result starts with a letter (prepends `i_` if not). Used for
/// `Icons.<name>` lookups where the .mil source is author-trusted
/// but we still want a syntactically valid Dart identifier.
fn sanitize_dart_identifier(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c);
        } else {
            out.push('_');
        }
    }
    match out.chars().next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => out,
        Some(_) => format!("i_{out}"),
        None => "i_unnamed".to_string(),
    }
}

// =====================================================================
// Expression string literals: neutralise string-template interpolation
// =====================================================================

/// Escape every `$` that sits inside a quoted string literal of an
/// `Expr`'s reconstructed source text (#15464).
///
/// `moslayout-compiler` rebuilds an `Expr` from its tokens and re-quotes
/// each STRING token, escaping `"`, `\`, `\n`, `\r` and `\t`. That is
/// enough for Swift, JavaScript and C#, but Dart expands `$name` and
/// `${...}` inside a double-quoted string. So an authored
///
/// ```text
/// If ( when: ( x == "${boom()}" ) ) { ... }
/// ```
///
/// would reach the generated file as live code inside the string,
/// getting around the grammar's restriction to names, literals and
/// operators. The shared compiler can't add the escape itself, because
/// `\$` is an invalid escape in Swift. So this backend does it, here.
///
/// A small scanner with two states:
///
/// | state         | on `"` or `'`           | on `\`           | on `$`     |
/// |---------------|-------------------------|------------------|------------|
/// | outside       | enter a string          | copy             | copy       |
/// | inside string | leave if the same quote | copy + next char | emit `\$`  |
///
/// "copy + next char" keeps an existing escape intact. The compiler
/// emits an author's backslash as `\\`, so `\\$` scans as the pair `\\`
/// followed by a bare `$`, which becomes `\\\$`: a backslash, then a
/// literal dollar. A `\$` that is already escaped stays as it is.
/// Single quotes are tracked too. The grammar never produces them, but a
/// hand-built IR could, and Dart interpolates inside single-quoted
/// strings as well.
///
/// Text outside string literals is copied byte for byte, so an
/// expression with no `$` inside a string comes out unchanged.
fn escape_interpolation_in_expr(expr: &str) -> String {
    let mut out = String::with_capacity(expr.len());
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for c in expr.chars() {
        match quote {
            None => {
                if c == '"' || c == '\'' {
                    quote = Some(c);
                }
                out.push(c);
            }
            Some(_) if escaped => {
                escaped = false;
                out.push(c);
            }
            Some(_) if c == '\\' => {
                escaped = true;
                out.push(c);
            }
            Some(_) if c == '$' => out.push_str("\\$"),
            Some(q) => {
                if c == q {
                    quote = None;
                }
                out.push(c);
            }
        }
    }
    out
}

/// Return a copy of `layout` with [`escape_interpolation_in_expr`]
/// applied to every `Expr` prop in the tree.
///
/// This runs once, at the entry point, instead of at each of the many
/// sinks that splice `Expr` text into generated code. A sink added later
/// is covered without anyone having to remember this issue.
fn layout_with_escaped_expr_strings(layout: &LayoutDef) -> LayoutDef {
    fn walk(node: &mut LayoutNode) {
        for prop in &mut node.props {
            if let LayoutPropValue::Expr(text) = &mut prop.value {
                if text.contains('$') {
                    *text = escape_interpolation_in_expr(text);
                }
            }
        }
        for child in &mut node.children {
            walk(child);
        }
    }
    let mut layout = layout.clone();
    walk(&mut layout.root);
    layout
}

/// Escape a string for inclusion inside a Dart `"..."` string literal.
/// Handles backslash, double-quote, dollar sign (Dart interpolates
/// `$ident` inside double-quoted strings), and newlines.
fn escape_dart_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '$' => out.push_str("\\$"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    out
}

// =====================================================================
// LayoutProp lookup helpers (same shape as React/Swift backends)
// =====================================================================

fn find_prop_value<'a>(node: &'a LayoutNode, name: &str) -> Option<&'a LayoutPropValue> {
    node.props.iter().find(|p| p.name == name).map(|p| &p.value)
}

/// Map a semantic glyph name to a Material widget that natively
/// expresses that semantic.  Returns `None` for any name not in the
/// table — the caller falls back to the standard
/// `Icon(Icons.<name>)` lowering.
///
/// Currently recognized:
///
/// | semantic name | Flutter widget                  |
/// |---|---|
/// | `"spinner"`   | `CircularProgressIndicator()`   |
///
/// Mirrors `mosaic-emit-xaml::semantic_glyph_xaml_element` so the
/// same toolkit `.mll` source (`Icon (glyph: "spinner")`) renders as
/// the correct native widget on every backend that has one.  New
/// entries land case-by-case as the toolkit demo surfaces them.
///
/// **Security:** values are `&'static str` literals only.  The table
/// must NEVER accept runtime input — that would be how a user-
/// controlled glyph name leaks into the lowering-decision space.
fn semantic_glyph_flutter_widget(name: &str) -> Option<&'static str> {
    match name {
        "spinner" => Some("CircularProgressIndicator()"),
        _ => None,
    }
}

fn find_string_prop<'a>(node: &'a LayoutNode, name: &str) -> Option<&'a str> {
    node.props.iter().find_map(|p| {
        if p.name == name {
            if let LayoutPropValue::String(s) = &p.value {
                return Some(s.as_str());
            }
        }
        None
    })
}

fn find_slot_ref_prop<'a>(node: &'a LayoutNode, name: &str) -> Option<&'a str> {
    node.props.iter().find_map(|p| {
        if p.name == name {
            if let LayoutPropValue::SlotRef(s) = &p.value {
                return Some(s.as_str());
            }
        }
        None
    })
}

fn bool_prop_expression(
    node: &LayoutNode,
    name: &str,
) -> Result<Option<String>, PipelineEmitError> {
    let Some(value) = find_prop_value(node, name) else {
        return Ok(None);
    };
    let expression = match value {
        LayoutPropValue::SlotRef(slot) => {
            let camel = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&camel)?;
            format!("_mosaicTruthy({camel})")
        }
        LayoutPropValue::Keyword(keyword) if keyword == "true" || keyword == "false" => {
            keyword.clone()
        }
        LayoutPropValue::Expr(expression) => {
            format!("_mosaicTruthy(({}))", expression.trim())
        }
        _ => return Ok(None),
    };
    Ok(Some(expression))
}

fn emit_host_surface(node: &LayoutNode, indent: usize) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let expression = if let Some(slot) = find_slot_ref_prop(node, "content") {
        let field = to_camel_case_first_lower(slot);
        validate_slot_or_field_name(&field)?;
        field
    } else {
        "const SizedBox.shrink()".to_string()
    };
    Ok(format!("{pad}{expression}\n"))
}

fn find_emit_ref_prop<'a>(node: &'a LayoutNode, name: &str) -> Option<&'a str> {
    node.props.iter().find_map(|p| {
        if p.name == name {
            if let LayoutPropValue::EmitRef(s) = &p.value {
                return Some(s.as_str());
            }
        }
        None
    })
}

fn find_keyword_prop<'a>(node: &'a LayoutNode, name: &str) -> Option<&'a str> {
    node.props.iter().find_map(|p| {
        if p.name == name {
            if let LayoutPropValue::Keyword(s) = &p.value {
                return Some(s.as_str());
            }
        }
        None
    })
}

/// Numeric-literal lookup. Used by HostNumberInput for `min`/`max`/
/// `step`. The IR carries these as `LayoutPropValue::Number(f64)`,
/// so there's no path for a user-controlled string to flow into the
/// generated Dart — the value is `Display`-formatted into a `/* min:
/// N, max: N */` comment, safe from injection.
fn find_number_prop(node: &LayoutNode, name: &str) -> Option<f64> {
    node.props.iter().find_map(|p| {
        if p.name == name {
            if let LayoutPropValue::Number(n) = &p.value {
                return Some(*n);
            }
        }
        None
    })
}

// =====================================================================
// UI39 — `Path`, a kernel drawing primitive (#12028 item 3)
// =====================================================================

/// `Path`'s resolved `.msl` paint props — `background`/`border-color`/
/// `border-width` (UI39 §3.2's zero-new-style-properties design: `Path`
/// reuses these three rather than inventing a fill/stroke vocabulary).
/// `fill`/`stroke` are `None` when the author didn't set the
/// corresponding prop, rather than defaulting to a colour — mirrors the
/// XAML lowering, where an unset `Fill`/`Stroke` renders nothing rather
/// than a surprise colour.
struct PathPaint {
    fill: Option<String>,
    stroke: Option<String>,
    stroke_width: f64,
}

fn path_paint(node: &LayoutNode, part_styles: &HashMap<String, String>) -> PathPaint {
    let style_props = node
        .part_name
        .as_deref()
        .and_then(|p| part_styles.get(p).map(String::as_str))
        .unwrap_or("");
    let m = parse_style_props(style_props);
    let fill = style_prop(&m, "background").and_then(|v| css_color_to_dart(v));
    let stroke = style_prop(&m, "border-color").and_then(|v| css_color_to_dart(v));
    let stroke_width = style_prop(&m, "border-width")
        .and_then(|v| parse_pixel_value(v).parse::<f64>().ok())
        .unwrap_or(0.0);
    PathPaint {
        fill,
        stroke,
        stroke_width,
    }
}

/// A `CustomPaint`'s `size:` hint, bounding the given coordinates.
/// `line`/`curve` coordinates are absolute — no offset is applied (see
/// `emit_path`) — and Flutter's `CustomPaint` does not clip painted
/// content to its declared `size` by default, so this is purely an
/// implicit sizing hint for `Stack` layout, not a correctness
/// requirement for the drawn geometry itself. Mirrors Qt's
/// `qml_shape_bounding_box_lines`.
fn path_bounding_size(xs: &[f64], ys: &[f64]) -> (f64, f64) {
    let w = xs.iter().copied().fold(0.0_f64, f64::max);
    let h = ys.iter().copied().fold(0.0_f64, f64::max);
    (w, h)
}

/// One `Path` geometry coordinate: a literal number, or a Dart expression
/// for a bound one.
///
/// Bound coordinates are how a `For` draws data — SpiceWorkbench's waveform
/// is `For ( each: slot: waveform-segments , as: segment ) { Path (kind:
/// line, x1: ( segment[0] ), …) }` — so a literal-only `Path` cannot render
/// any plot (#16926). The widget tree is rebuilt from its fields, so a bound
/// coordinate is simply an expression where the literal would go:
///
/// | Authored            | Dart                       |
/// |---------------------|----------------------------|
/// | `x1: 28`            | `28`                       |
/// | `x1: slot: start-x` | `(startX).toDouble()`      |
/// | `x1: ( seg[0] )`    | `(seg[0]).toDouble()`      |
///
/// `.toDouble()` is defined on `num`, so it accepts an `int` or `double`
/// element, and a `dynamic` one at run time. A value that is not finite (a
/// diverged simulation's `NaN` or `Infinity`) becomes `0.0`, the posture
/// UI36 takes for live numbers: `Size(Infinity, …)` throws during layout. The
/// guard is an inline closure, `((double v) => v.isFinite ? v : 0.0)(…)`, so
/// literal-only files gain no helper.
#[derive(Debug, Clone)]
enum PathCoord {
    Literal(f64),
    Bound(String),
}

impl PathCoord {
    /// The value as Dart source.
    fn dart(&self) -> String {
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

/// `(e).toDouble()` as Dart source, with a non-finite result replaced by `0.0`.
fn dart_finite_double(expression: &str) -> String {
    format!("((double v) => v.isFinite ? v : 0.0)(({expression}).toDouble())")
}

/// A circle's radius: like [`required_path_coord`], but a bound radius is
/// also floored at `0`. `Container(width: -10)` fails Flutter's constraint
/// assertion.
fn required_path_radius(node: &LayoutNode) -> Result<PathCoord, PipelineEmitError> {
    Ok(match required_path_coord(node, "r")? {
        PathCoord::Bound(expr) => PathCoord::Bound(format!("({expr}).clamp(0.0, double.infinity)")),
        literal => literal,
    })
}

/// Read a required `Path` geometry prop, e.g. `cx`/`cy`/`r`/`x1`, as a
/// literal or a binding (see [`PathCoord`]). A missing prop is still a clear
/// compile error, never a silent `0`.
fn required_path_coord(node: &LayoutNode, prop_name: &str) -> Result<PathCoord, PipelineEmitError> {
    match find_prop_value(node, prop_name) {
        Some(LayoutPropValue::Number(n)) => Ok(PathCoord::Literal(*n)),
        Some(LayoutPropValue::SlotRef(slot)) => {
            let field = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&field)?;
            Ok(PathCoord::Bound(dart_finite_double(&field)))
        }
        Some(LayoutPropValue::Expr(expression)) if !expression.trim().is_empty() => {
            Ok(PathCoord::Bound(dart_finite_double(expression.trim())))
        }
        _ => Err(PipelineEmitError::UnknownPrimitive(format!(
            "Path missing required numeric prop '{prop_name}:'"
        ))),
    }
}

/// A `Size(width, height)` bounding the given coordinates, as Dart source.
///
/// All-literal geometry keeps [`path_bounding_size`]'s `const Size(w, h)`, so
/// it lowers byte-identically to before bindings existed. A bound coordinate
/// drops the `const` and folds the extent at run time, from `0` as the
/// literal helper does, without needing a `dart:math` import.
fn path_bounding_size_dart(xs: &[PathCoord], ys: &[PathCoord]) -> String {
    if let (Some(xs), Some(ys)) = (PathCoord::all_literal(xs), PathCoord::all_literal(ys)) {
        let (w, h) = path_bounding_size(&xs, &ys);
        return format!("const Size({w}, {h})");
    }
    let extent = |coords: &[PathCoord]| {
        let parts: Vec<String> = coords.iter().map(PathCoord::dart).collect();
        format!("<double>[{}].fold(0.0, (a, b) => b > a ? b : a)", parts.join(", "))
    };
    format!("Size({}, {})", extent(xs), extent(ys))
}

/// An `Offset(x, y)` as Dart source: `const` only when both are literal.
fn path_offset_dart(x: &PathCoord, y: &PathCoord) -> String {
    match (x, y) {
        (PathCoord::Literal(x), PathCoord::Literal(y)) => format!("const Offset({x}, {y})"),
        _ => format!("Offset({}, {})", x.dart(), y.dart()),
    }
}

/// `Path [name] (kind: circle|line|curve, ...)` → a native Flutter
/// lowering. UI39 §3.1's four shape kinds; `arc` is a stretch goal not
/// implemented in this PR — falls through to a named "not yet
/// supported" error, matching the XAML and Qt lowerings' posture for
/// the same gap.
///
/// `circle` reuses `Container(decoration: BoxDecoration(shape:
/// BoxShape.circle, ...))` directly — `BoxDecoration` already has
/// native `color`/`border` properties matching `background`/
/// `border-color`+`border-width` 1:1, the same reuse Qt's `Rectangle`
/// lowering made for the same shape. `line`/`curve` have no equivalent
/// native declarative widget, so they lower to a `CustomPaint` backed
/// by one of two small painter classes emitted once per file when
/// `Path` is present anywhere in the tree (see `emit_path_helpers`),
/// using absolute, un-offset canvas coordinates — mirrors Qt's
/// `ShapePath`, whose `startX`/`startY`/`PathLine`/`PathQuad` points
/// are also the literal authored coordinates with no origin shift,
/// since the containing canvas already sits at the `Stack`'s own
/// `(0, 0)`.
///
/// Only `circle` needs explicit placement: a `Container` always draws
/// from its OWN top-left corner, so two overlapping circles (the
/// crescent moon) need `Positioned(left: cx - r, top: cy - r, ...)` to
/// land at their authored centers instead of collapsing onto Flutter
/// `Stack`'s default top-left-aligned, un-positioned-child placement.
/// Unlike WinUI's `Margin` (valid in any panel) or QML's implicit-`Item`
/// positioning (valid in any non-Layout parent), `Positioned` only
/// type-checks as a *direct* `Stack` child, so this wraps in
/// `Positioned` only when `direct_stack_child` (threaded via
/// `TableCtx`, mirroring `direct_row_child`) confirms the immediate
/// parent actually is one — a standalone circle (no `Stack` parent)
/// renders unwrapped, sized to its own `2r × 2r` box, since `Positioned`
/// would otherwise panic at runtime outside a `Stack`. `line`/`curve`
/// never need this: their own drawn geometry already encodes the
/// correct offset from `(0, 0)`, and an un-positioned `Stack` child
/// already renders at `(0, 0)` by default (`Stack`'s own `alignment`
/// default is top-left).
fn emit_path(
    node: &LayoutNode,
    indent: usize,
    part_styles: &HashMap<String, String>,
    direct_stack_child: bool,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let paint = path_paint(node, part_styles);
    let kind = find_keyword_prop(node, "kind").ok_or_else(|| {
        PipelineEmitError::UnknownPrimitive("Path missing required prop 'kind:'".to_string())
    })?;

    match kind {
        "circle" => {
            let cx = required_path_coord(node, "cx")?;
            let cy = required_path_coord(node, "cy")?;
            let r = required_path_radius(node)?;
            // All-literal geometry keeps its computed numbers; any binding
            // writes the same arithmetic as a Dart expression.
            let (left, top) = match PathCoord::all_literal(&[cx.clone(), cy.clone(), r.clone()]) {
                Some(v) => ((v[0] - v[2]).to_string(), (v[1] - v[2]).to_string()),
                None => (
                    format!("{} - {}", cx.dart(), r.dart()),
                    format!("{} - {}", cy.dart(), r.dart()),
                ),
            };
            let d = match &r {
                PathCoord::Literal(r) => (2.0 * r).to_string(),
                PathCoord::Bound(_) => format!("2 * {}", r.dart()),
            };
            let fill = paint.fill.as_deref().unwrap_or("null");
            let border = match &paint.stroke {
                Some(stroke) => format!(
                    "Border.all(color: {stroke}, width: {width})",
                    width = paint.stroke_width
                ),
                None => "null".to_string(),
            };
            let container = format!(
                "Container(width: {d}, height: {d}, decoration: BoxDecoration(shape: BoxShape.circle, color: {fill}, border: {border}))"
            );
            if direct_stack_child {
                Ok(format!(
                    "{pad}Positioned(left: {left}, top: {top}, child: {container})\n"
                ))
            } else {
                Ok(format!("{pad}{container}\n"))
            }
        }
        "line" => {
            let x1 = required_path_coord(node, "x1")?;
            let y1 = required_path_coord(node, "y1")?;
            let x2 = required_path_coord(node, "x2")?;
            let y2 = required_path_coord(node, "y2")?;
            let size = path_bounding_size_dart(&[x1.clone(), x2.clone()], &[y1.clone(), y2.clone()]);
            let start = path_offset_dart(&x1, &y1);
            let end = path_offset_dart(&x2, &y2);
            let fill = paint.fill.as_deref().unwrap_or("null");
            let stroke = paint.stroke.as_deref().unwrap_or("null");
            Ok(format!(
                "{pad}CustomPaint(size: {size}, painter: _MosaicLinePainter(start: {start}, end: {end}, fill: {fill}, stroke: {stroke}, strokeWidth: {sw}))\n",
                sw = paint.stroke_width,
            ))
        }
        "curve" => {
            let x1 = required_path_coord(node, "x1")?;
            let y1 = required_path_coord(node, "y1")?;
            let cx = required_path_coord(node, "cx")?;
            let cy = required_path_coord(node, "cy")?;
            let x2 = required_path_coord(node, "x2")?;
            let y2 = required_path_coord(node, "y2")?;
            let size = path_bounding_size_dart(
                &[x1.clone(), cx.clone(), x2.clone()],
                &[y1.clone(), cy.clone(), y2.clone()],
            );
            let start = path_offset_dart(&x1, &y1);
            let control = path_offset_dart(&cx, &cy);
            let end = path_offset_dart(&x2, &y2);
            let fill = paint.fill.as_deref().unwrap_or("null");
            let stroke = paint.stroke.as_deref().unwrap_or("null");
            Ok(format!(
                "{pad}CustomPaint(size: {size}, painter: _MosaicCurvePainter(start: {start}, control: {control}, end: {end}, fill: {fill}, stroke: {stroke}, strokeWidth: {sw}))\n",
                sw = paint.stroke_width,
            ))
        }
        "arc" => Err(PipelineEmitError::UnknownPrimitive(
            "Path kind 'arc' is not yet supported by the Flutter emitter (deferred per spec PR sequence)".to_string(),
        )),
        other => Err(PipelineEmitError::UnknownPrimitive(format!(
            "Path kind '{other}' is not a recognized shape kind (expected circle, line, curve, or arc)"
        ))),
    }
}

/// UI39 `Path`'s `line`/`curve` painter classes, emitted once per file
/// when `Path` is present anywhere in the tree (gated by `uses_path` in
/// `from_pipeline`, mirroring `emit_drag_helpers`/`emit_dialog_helper`'s
/// existing "shared top-level helper, emitted once" pattern). `circle`
/// needs no painter class — it lowers directly to `Container` +
/// `BoxDecoration(shape: BoxShape.circle)` in `emit_path`.
fn emit_path_helpers() -> String {
    r#"class _MosaicLinePainter extends CustomPainter {
  const _MosaicLinePainter({
    required this.start,
    required this.end,
    this.fill,
    this.stroke,
    this.strokeWidth = 0,
  });

  final Offset start;
  final Offset end;
  final Color? fill;
  final Color? stroke;
  final double strokeWidth;

  @override
  void paint(Canvas canvas, Size size) {
    final path = Path()
      ..moveTo(start.dx, start.dy)
      ..lineTo(end.dx, end.dy);
    if (fill != null) {
      canvas.drawPath(path, Paint()..color = fill!..style = PaintingStyle.fill);
    }
    if (stroke != null) {
      canvas.drawPath(
        path,
        Paint()
          ..color = stroke!
          ..style = PaintingStyle.stroke
          ..strokeWidth = strokeWidth,
      );
    }
  }

  @override
  bool shouldRepaint(covariant _MosaicLinePainter oldDelegate) =>
      oldDelegate.start != start ||
      oldDelegate.end != end ||
      oldDelegate.fill != fill ||
      oldDelegate.stroke != stroke ||
      oldDelegate.strokeWidth != strokeWidth;
}

class _MosaicCurvePainter extends CustomPainter {
  const _MosaicCurvePainter({
    required this.start,
    required this.control,
    required this.end,
    this.fill,
    this.stroke,
    this.strokeWidth = 0,
  });

  final Offset start;
  final Offset control;
  final Offset end;
  final Color? fill;
  final Color? stroke;
  final double strokeWidth;

  @override
  void paint(Canvas canvas, Size size) {
    final path = Path()
      ..moveTo(start.dx, start.dy)
      ..quadraticBezierTo(control.dx, control.dy, end.dx, end.dy);
    if (fill != null) {
      canvas.drawPath(path, Paint()..color = fill!..style = PaintingStyle.fill);
    }
    if (stroke != null) {
      canvas.drawPath(
        path,
        Paint()
          ..color = stroke!
          ..style = PaintingStyle.stroke
          ..strokeWidth = strokeWidth,
      );
    }
  }

  @override
  bool shouldRepaint(covariant _MosaicCurvePainter oldDelegate) =>
      oldDelegate.start != start ||
      oldDelegate.control != control ||
      oldDelegate.end != end ||
      oldDelegate.fill != fill ||
      oldDelegate.stroke != stroke ||
      oldDelegate.strokeWidth != strokeWidth;
}
"#
    .to_string()
}

/// Emit the one file-local helper that gives Flutter `Row` and `Column` the
/// mosstyle `gap` contract (UI85).
///
/// The input list is already evaluated when this function runs. That matters
/// for Mosaic's `If` and `For` lowering: spacing source expressions directly
/// could leave a separator behind when a conditional widget is absent. Walking
/// the completed list inserts exactly one separator between the widgets that
/// actually exist.
fn emit_flex_gap_helper() -> String {
    r#"List<Widget> _mosaicWithGap(
  List<Widget> children,
  double gap,
  Axis axis,
) {
  if (children.length < 2 || gap <= 0) {
    return children;
  }
  final spaced = <Widget>[];
  for (final child in children) {
    if (spaced.isNotEmpty) {
      spaced.add(
        axis == Axis.horizontal
            ? SizedBox(width: gap)
            : SizedBox(height: gap),
      );
    }
    spaced.add(child);
  }
  return spaced;
}
"#
    .to_string()
}

// Suppress unused-warning for LayoutProp import — the helpers above
// use the type implicitly via destructuring `p.value`.
#[allow(dead_code)]
fn _layout_prop_kindcheck(_: LayoutProp) {}

// =====================================================================
// Tests
// =====================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use mosmodel_compiler::{EmitParam, ListInnerType};

    fn empty_style(name: &str) -> StyleDef {
        StyleDef {
            component_name: name.to_string(),
            parts: Vec::new(),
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

    fn layout(name: &str, root: LayoutNode) -> LayoutDef {
        LayoutDef {
            component_name: name.to_string(),
            root,
        }
    }

    fn node(tag: &str) -> LayoutNode {
        LayoutNode {
            tag: tag.to_string(),
            part_name: None,
            props: Vec::new(),
            children: Vec::new(),
        }
    }

    fn node_with(tag: &str, props: Vec<LayoutProp>, children: Vec<LayoutNode>) -> LayoutNode {
        LayoutNode {
            tag: tag.to_string(),
            part_name: None,
            props,
            children,
        }
    }

    // ----- A bare-NAME Text reads the variable ---------------------------

    fn bare_text(name: &str) -> LayoutNode {
        node_with(
            "Text",
            vec![LayoutProp {
                name: "content".into(),
                value: LayoutPropValue::Keyword(name.into()),
            }],
            vec![],
        )
    }

    fn for_over_rows(binding: &str, index: Option<&str>, body: LayoutNode) -> LayoutNode {
        let mut props = vec![
            LayoutProp {
                name: "each".into(),
                value: LayoutPropValue::SlotRef("rows".into()),
            },
            LayoutProp {
                name: "as".into(),
                value: LayoutPropValue::Keyword(binding.into()),
            },
        ];
        if let Some(index) = index {
            props.push(LayoutProp {
                name: "index".into(),
                value: LayoutPropValue::Keyword(index.into()),
            });
        }
        node_with("For", props, vec![body])
    }

    /// A bare NAME in `content:` reads the variable it names, in both `For`
    /// lowerings: the spread a Column's children list takes, and the
    /// standalone `Column(children: …)` a single-child parent takes.
    ///
    /// | authored                      | emitted                                      |
    /// |-------------------------------|----------------------------------------------|
    /// | `content: display-name`       | `Text(displayName.toString())`               |
    /// | spread, `as: row-item`        | `...rows.map((rowItem) => Text(rowItem.toString()))` |
    /// | spread, `index: i`            | `final i = entry.key;` … `Text(i.toString())` |
    /// | standalone, `as: row`         | `rows.map((row) => Text(row.toString()))`    |
    ///
    /// Before the fix each was `const Text("")`, and because a loop picks its
    /// parameter by scanning the emitted body, the loops also threw the
    /// binding away: `rows.map((_) => const Text(""))`.
    #[test]
    fn text_content_bare_name_reads_the_variable() {
        let m = component(
            "Ledger",
            vec![
                slot("rows", SlotType::List(Box::new(ListInnerType::Text)), true),
                slot("display-name", SlotType::Text, true),
            ],
            vec![],
        );
        let l = layout(
            "Ledger",
            node_with(
                "Column",
                vec![],
                vec![
                    bare_text("display-name"),
                    for_over_rows("row-item", None, bare_text("row-item")),
                    for_over_rows("row", Some("i"), bare_text("i")),
                    node_with(
                        "Box",
                        vec![],
                        vec![for_over_rows("row", None, bare_text("row"))],
                    ),
                ],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Ledger"))
            .unwrap()
            .output;
        for needle in [
            "Text(displayName.toString())",
            "...rows.map((rowItem) => Text(rowItem.toString()))",
            "final i = entry.key;",
            "return Text(i.toString());",
            "Column(children: rows.map((row) => Text(row.toString())).toList())",
        ] {
            assert!(out.contains(needle), "missing `{needle}` in:\n{out}");
        }
        assert!(!out.contains("const Text(\"\")"), "{out}");
        assert!(!out.contains("map((_) =>"), "{out}");
    }

    /// A bare-NAME `content:` becomes a Dart identifier, so a spelling that
    /// cannot be one is refused, the gate every other bare-NAME prop applies
    /// (`validate_slot_or_field_name`). The moslayout lexer cannot produce
    /// such a NAME today; this pins the defence if it ever loosens.
    #[test]
    fn text_bare_name_content_refuses_an_unsafe_identifier() {
        let m = component("Hostile", vec![], vec![]);
        let l = layout(
            "Hostile",
            node_with("Column", vec![], vec![bare_text("x\"); evil(\"")]),
        );
        let err = from_pipeline(&m, &l, &empty_style("Hostile")).unwrap_err();
        assert!(
            matches!(err, PipelineEmitError::UnsafeSlotName(_)),
            "unexpected error: {err:?}"
        );
    }

    // ----- Smoke: empty Box compiles to a Container ---------------------

    #[test]
    fn empty_box_lowers_to_container() {
        let m = component("X", vec![], vec![]);
        let l = layout("X", node("Box"));
        let r = from_pipeline(&m, &l, &empty_style("X")).expect("ok");
        assert!(r.output.contains(
            "import 'package:flutter/material.dart' hide Checkbox, Radio, Slider, Tooltip;"
        ));
        assert!(r.output.contains("class X extends StatelessWidget"));
        assert!(r.output.contains("Container("));
        assert!(!r.output.contains("_mosaicTruthy"));
    }

    #[test]
    fn plain_single_child_box_elides_unnecessary_container() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "Box",
                vec![],
                vec![node_with(
                    "Text",
                    vec![LayoutProp {
                        name: "content".into(),
                        value: LayoutPropValue::String("hello".into()),
                    }],
                    vec![],
                )],
            ),
        );
        let output = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;

        assert!(output.contains("Text(\"hello\")"), "{output}");
        assert!(!output.contains("Container(\n"), "{output}");
    }

    // ----- Event union: zero emits emits a sealed base class -----------

    #[test]
    fn zero_emit_component_emits_sealed_base_class() {
        let m = component("X", vec![], vec![]);
        let l = layout("X", node("Box"));
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            r.output.contains("sealed class XEvent"),
            "expected `sealed class XEvent`, got:\n{}",
            r.output
        );
        assert!(r.output.contains("String get mosaicName;"));
        assert!(r
            .output
            .contains("Map<String, Object?> get mosaicPayload => const {};"));
        assert!(r.output.contains("Map<String, Object?> get mosaicEnvelope"));
    }

    // ----- Event union: one emit with payload --------------------------

    #[test]
    fn emit_with_payload_lowers_to_subclass_with_required_fields() {
        let m = component(
            "Grid",
            vec![],
            vec![emit(
                "onNavigate",
                vec![
                    EmitParam {
                        name: "row".into(),
                        r#type: EmitPayloadType::Number,
                    },
                    EmitParam {
                        name: "col".into(),
                        r#type: EmitPayloadType::Number,
                    },
                ],
            )],
        );
        let l = layout("Grid", node("Box"));
        let r = from_pipeline(&m, &l, &empty_style("Grid")).unwrap();
        let out = &r.output;
        assert!(out.contains("class GridEventNavigate extends GridEvent"));
        assert!(out.contains("final num row;"));
        assert!(out.contains("final num col;"));
        assert!(out.contains("required this.row,"));
        assert!(out.contains("required this.col,"));
        assert!(out.contains("String get mosaicName => \"onNavigate\";"));
        assert!(out.contains("Map<String, Object?> get mosaicPayload => {'row': row, 'col': col};"));
    }

    // ----- Slot lowering: required vs optional + dispatch field --------

    #[test]
    fn required_slot_becomes_required_named_param_with_nonnullable_type() {
        let m = component(
            "Profile",
            vec![slot("display-name", SlotType::Text, true)],
            vec![],
        );
        let l = layout("Profile", node("Box"));
        let r = from_pipeline(&m, &l, &empty_style("Profile")).unwrap();
        let out = &r.output;
        assert!(out.contains("final String displayName;"));
        assert!(out.contains("required this.displayName,"));
        assert!(
            out.contains("final void Function(ProfileEvent) dispatch;"),
            "expected dispatch field, got:\n{out}"
        );
        assert!(out.contains("required this.dispatch,"));
    }

    #[test]
    fn optional_slot_becomes_nullable_named_param() {
        let m = component(
            "Profile",
            vec![slot("subtitle", SlotType::Text, false)],
            vec![],
        );
        let l = layout("Profile", node("Box"));
        let r = from_pipeline(&m, &l, &empty_style("Profile")).unwrap();
        let out = &r.output;
        assert!(out.contains("final String? subtitle;"));
        assert!(
            out.contains("    this.subtitle,") && !out.contains("required this.subtitle,"),
            "optional slot must NOT be `required`, got:\n{out}"
        );
    }

    #[test]
    fn defaulted_slots_are_non_nullable_with_constructor_defaults() {
        let mut title = slot("title", SlotType::Text, false);
        title.default = Some(SlotDefault::Text("Ready".into()));
        let mut count = slot("count", SlotType::Number, false);
        count.default = Some(SlotDefault::Number(3.0));
        let mut enabled = slot("enabled", SlotType::Bool, false);
        enabled.default = Some(SlotDefault::Bool(true));
        let m = component("Profile", vec![title, count, enabled], vec![]);
        let l = layout("Profile", node("Box"));
        let out = from_pipeline(&m, &l, &empty_style("Profile"))
            .unwrap()
            .output;

        assert!(out.contains("final String title;"), "{out}");
        assert!(out.contains("final double count;"), "{out}");
        assert!(out.contains("final bool enabled;"), "{out}");
        assert!(out.contains("this.title = \"Ready\","), "{out}");
        assert!(out.contains("this.count = 3.0,"), "{out}");
        assert!(out.contains("this.enabled = true,"), "{out}");
    }

    // ----- Container nesting: Row/Column children walk -----------------

    #[test]
    fn row_with_text_children_lowers_to_dart_row() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "Row",
                vec![],
                vec![
                    node_with(
                        "Text",
                        vec![LayoutProp {
                            name: "content".into(),
                            value: LayoutPropValue::String("Hello".into()),
                        }],
                        vec![],
                    ),
                    node_with(
                        "Text",
                        vec![LayoutProp {
                            name: "content".into(),
                            value: LayoutPropValue::String("World".into()),
                        }],
                        vec![],
                    ),
                ],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        let out = &r.output;
        assert!(out.contains("Row("), "expected `Row(`, got:\n{out}");
        assert!(
            out.contains("Text(\"Hello\")"),
            "expected Hello, got:\n{out}"
        );
        assert!(
            out.contains("Text(\"World\")"),
            "expected World, got:\n{out}"
        );
    }

    // ----- Text with slot ref --------------------------------------------

    #[test]
    fn text_with_slot_ref_uses_bare_identifier() {
        let m = component("X", vec![slot("greeting", SlotType::Text, true)], vec![]);
        let l = layout(
            "X",
            node_with(
                "Text",
                vec![LayoutProp {
                    name: "content".into(),
                    value: LayoutPropValue::SlotRef("greeting".into()),
                }],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            r.output.contains("Text(greeting)"),
            "expected `Text(greeting)`, got:\n{}",
            r.output
        );
    }

    #[test]
    fn text_accessibility_metadata_lowers_to_flutter_semantics() {
        let m = component(
            "Title",
            vec![slot("spoken-title", SlotType::Text, true)],
            vec![],
        );
        let l = layout(
            "Title",
            node_with(
                "Text",
                vec![
                    LayoutProp {
                        name: "content".into(),
                        value: LayoutPropValue::String("Visible title".into()),
                    },
                    LayoutProp {
                        name: "a11y-label".into(),
                        value: LayoutPropValue::SlotRef("spoken-title".into()),
                    },
                    LayoutProp {
                        name: "a11y-role".into(),
                        value: LayoutPropValue::Keyword("heading".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Title")).unwrap().output;
        assert!(out.contains(
            "Semantics(label: spokenTitle, excludeSemantics: true, header: true, child: Text(\"Visible title\"))"
        ));

        let hidden = layout(
            "Hidden",
            node_with(
                "Text",
                vec![LayoutProp {
                    name: "a11y-hidden".into(),
                    value: LayoutPropValue::Keyword("true".into()),
                }],
                vec![],
            ),
        );
        let hidden_out = from_pipeline(
            &component("Hidden", vec![], vec![]),
            &hidden,
            &empty_style("Hidden"),
        )
        .unwrap()
        .output;
        assert!(hidden_out.contains("ExcludeSemantics(child: const Text(\"\"))"));
    }

    // ----- HostButton + onTap dispatch placeholder ---------------------

    #[test]
    fn host_button_with_string_label_emits_elevated_button() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "HostButton",
                vec![LayoutProp {
                    name: "label".into(),
                    value: LayoutPropValue::String("Save".into()),
                }],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        let out = &r.output;
        assert!(out.contains("ElevatedButton"));
        assert!(out.contains("Text(\"Save\")"));
    }

    #[test]
    fn host_button_with_on_click_emits_dispatch_handler() {
        let m = component("X", vec![], vec![emit("onClick", vec![])]);
        let l = layout(
            "X",
            node_with(
                "HostButton",
                vec![
                    LayoutProp {
                        name: "label".into(),
                        value: LayoutPropValue::String("Save".into()),
                    },
                    LayoutProp {
                        name: "onClick".into(),
                        value: LayoutPropValue::EmitRef("onClick".into()),
                    },
                ],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        let out = &r.output;
        assert!(out.contains("onPressed: () => dispatch(XEventClick())"));
        assert!(out.contains("Text(\"Save\")"));
    }

    /// UI29-2 §2.1.1: in a `For`, an `( index : number )` `onToggle` gets the
    /// row index (not a 0/1 flag), and a row expression drives the box by
    /// truthiness.
    #[test]
    fn host_checkbox_inside_indexed_for_dispatches_index_payload() {
        let m = component(
            "Checklist",
            vec![slot(
                "items",
                SlotType::List(Box::new(ListInnerType::Text)),
                true,
            )],
            vec![emit(
                "onToggle",
                vec![EmitParam {
                    name: "index".into(),
                    r#type: EmitPayloadType::Number,
                }],
            )],
        );
        let prop = |name: &str, value: LayoutPropValue| LayoutProp {
            name: name.into(),
            value,
        };
        let l = layout(
            "Checklist",
            node_with(
                "Column",
                vec![],
                vec![node_with(
                    "For",
                    vec![
                        prop("each", LayoutPropValue::SlotRef("items".into())),
                        prop("as", LayoutPropValue::Keyword("item".into())),
                        prop("index", LayoutPropValue::Keyword("i".into())),
                    ],
                    vec![node_with(
                        "HostCheckbox",
                        vec![
                            prop("checked", LayoutPropValue::Expr("item".into())),
                            prop("label", LayoutPropValue::Expr("item".into())),
                            prop("onToggle", LayoutPropValue::EmitRef("onToggle".into())),
                        ],
                        vec![],
                    )],
                )],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Checklist"))
            .unwrap()
            .output;
        assert!(
            out.contains(
                "Row(children: [material.Checkbox(value: _mosaicTruthy((item)), onChanged: (v) { dispatch(ChecklistEventToggle(index: i)); }), Text(item)])"
            ),
            "expected an index-dispatching checkbox labelled by the row, got:\n{out}"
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
            vec![emit(
                "onSelect",
                vec![EmitParam {
                    name: "index".into(),
                    r#type: EmitPayloadType::Number,
                }],
            )],
        );
        let l = layout(
            "ListGroup",
            node_with(
                "Column",
                vec![],
                vec![node_with(
                    "For",
                    vec![
                        LayoutProp {
                            name: "each".into(),
                            value: LayoutPropValue::SlotRef("items".into()),
                        },
                        LayoutProp {
                            name: "as".into(),
                            value: LayoutPropValue::Keyword("item".into()),
                        },
                        LayoutProp {
                            name: "index".into(),
                            value: LayoutPropValue::Keyword("i".into()),
                        },
                    ],
                    vec![node_with(
                        "HostButton",
                        vec![
                            LayoutProp {
                                name: "label".into(),
                                value: LayoutPropValue::Keyword("item".into()),
                            },
                            LayoutProp {
                                name: "a11y-label".into(),
                                value: LayoutPropValue::Expr("item".into()),
                            },
                            LayoutProp {
                                name: "onClick".into(),
                                value: LayoutPropValue::EmitRef("onSelect".into()),
                            },
                        ],
                        vec![],
                    )],
                )],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("ListGroup"))
            .unwrap()
            .output;
        assert!(
            out.contains("final i = entry.key;"),
            "expected indexed For binding, got:\n{out}"
        );
        assert!(
            out.contains("dispatch(ListGroupEventSelect(index: i))"),
            "expected HostButton to dispatch index payload, got:\n{out}"
        );
        assert!(
            out.contains("Text(item)"),
            "expected HostButton label to use For item binding, got:\n{out}"
        );
        assert!(
            // An empty name falls back to the visible label (#15427).
            out.contains(
                "Semantics(label: ((item).isEmpty ? (item) : (item)), button: true, enabled:"
            ),
            "expected HostButton accessible name to use the For expression, got:\n{out}"
        );
    }

    /// UI86: `selected:` lands on the button's `Semantics` node, after
    /// `enabled` (the release-lane contract pins the text before it).
    #[test]
    fn host_button_selected_lowers_to_semantics_selected() {
        let m = component("X", vec![], vec![]);
        let button = |props: Vec<LayoutProp>| LayoutNode {
            tag: "HostButton".to_string(),
            part_name: None,
            props,
            children: vec![],
        };
        let label = LayoutProp {
            name: "label".into(),
            value: LayoutPropValue::String("Board".into()),
        };
        let selected = |value: LayoutPropValue| LayoutProp {
            name: "selected".into(),
            value,
        };
        for (value, expected) in [
            (LayoutPropValue::Keyword("true".into()), "selected: true"),
            (
                LayoutPropValue::SlotRef("is-current".into()),
                "selected: _mosaicTruthy(isCurrent)",
            ),
            (
                LayoutPropValue::Keyword("flag".into()),
                "selected: _mosaicTruthy(flag)",
            ),
            (
                LayoutPropValue::Expr("( i == selectedIndex )".into()),
                "selected: _mosaicTruthy((( i == selectedIndex )))",
            ),
        ] {
            let node = button(vec![label.clone(), selected(value)]);
            assert!(host_button_selected_is_native(&node));
            let out = from_pipeline(&m, &layout("X", node), &empty_style("X"))
                .unwrap()
                .output;
            assert!(
                out.contains(&format!(
                    "Semantics(label: \"Board\", button: true, enabled: true, {expected}, onTap:"
                )),
                "expected {expected} in:\n{out}"
            );
        }
        let plain = button(vec![label]);
        assert!(!host_button_selected_is_native(&plain));
        let out = from_pipeline(&m, &layout("X", plain), &empty_style("X"))
            .unwrap()
            .output;
        assert!(
            !out.contains("Semantics("),
            "absent selected must add nothing:\n{out}"
        );
        assert!(!host_button_selected_is_native(&button(vec![selected(
            LayoutPropValue::Number(1.0)
        )])));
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
            vec![emit(
                "onChange",
                vec![EmitParam {
                    name: "value".into(),
                    r#type: EmitPayloadType::Text,
                }],
            )],
        );
        let l = layout(
            "SelectMenu",
            node_with(
                "Column",
                vec![],
                vec![node_with(
                    "For",
                    vec![
                        LayoutProp {
                            name: "each".into(),
                            value: LayoutPropValue::SlotRef("options".into()),
                        },
                        LayoutProp {
                            name: "as".into(),
                            value: LayoutPropValue::Keyword("option".into()),
                        },
                    ],
                    vec![node_with(
                        "HostButton",
                        vec![
                            LayoutProp {
                                name: "label".into(),
                                value: LayoutPropValue::Keyword("option".into()),
                            },
                            LayoutProp {
                                name: "onClick".into(),
                                value: LayoutPropValue::EmitRef("onChange".into()),
                            },
                        ],
                        vec![],
                    )],
                )],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("SelectMenu"))
            .unwrap()
            .output;
        assert!(
            out.contains("dispatch(SelectMenuEventChange(value: option))"),
            "expected HostButton to dispatch item payload, got:\n{out}"
        );
        assert!(
            out.contains("Text(option)"),
            "expected HostButton label to use For item binding, got:\n{out}"
        );
    }

    #[test]
    fn host_button_with_part_style_emits_button_style() {
        let style = StyleDef {
            component_name: "X".into(),
            parts: vec![PartStyle {
                name: "danger".into(),
                base: vec![
                    StyleProp {
                        name: "background".into(),
                        value: "#f87171".into(),
                    },
                    StyleProp {
                        name: "color".into(),
                        value: "#1a1a2e".into(),
                    },
                    StyleProp {
                        name: "padding".into(),
                        value: "10px".into(),
                    },
                    StyleProp {
                        name: "border-color".into(),
                        value: "#7f1d1d".into(),
                    },
                    StyleProp {
                        name: "border-width".into(),
                        value: "2px".into(),
                    },
                    StyleProp {
                        name: "border-radius".into(),
                        value: "7px".into(),
                    },
                ],
                transitions: vec![],
                states: Vec::new(),
            }],
        };
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            LayoutNode {
                tag: "HostButton".into(),
                part_name: Some("danger".into()),
                props: vec![LayoutProp {
                    name: "label".into(),
                    value: LayoutPropValue::String("Again".into()),
                }],
                children: vec![],
            },
        );
        let r = from_pipeline(&m, &l, &style).unwrap();
        let out = &r.output;
        assert!(
            out.contains("style: ButtonStyle("),
            "missing ButtonStyle:\n{out}"
        );
        // Material's own 64x36 floor is not something the .msl asked for:
        // without this, an authored `padding: 3` around one glyph still
        // measured 64x48 (#14858).
        assert!(
            out.contains("minimumSize: WidgetStatePropertyAll(Size.zero)"),
            "a styled button must not keep Material's default minimum:\n{out}"
        );
        // Deliberately absent: shrinkWrap would also shrink the TOUCH
        // target below the 48dp accessibility minimum. Only the painted
        // box should follow the authored padding.
        assert!(
            !out.contains("MaterialTapTargetSize.shrinkWrap"),
            "the 48dp tap target must survive:\n{out}"
        );
        assert!(
            out.contains("backgroundColor: WidgetStatePropertyAll(const Color(0xFFF87171))"),
            "missing background style:\n{out}"
        );
        assert!(
            out.contains("foregroundColor: WidgetStatePropertyAll(const Color(0xFF1A1A2E))"),
            "missing foreground style:\n{out}"
        );
        assert!(
            out.contains("padding: WidgetStatePropertyAll(const EdgeInsets.all(10))"),
            "missing padding style:\n{out}"
        );
        assert!(
            out.contains("borderRadius: BorderRadius.circular(7)"),
            "missing border radius style:\n{out}"
        );
        assert!(
            out.contains("side: BorderSide(color: const Color(0xFF7F1D1D), width: 2)"),
            "missing border side style:\n{out}"
        );
    }

    #[test]
    fn host_button_padding_resolves_each_edge_with_longhand_precedence() {
        let style = StyleDef {
            component_name: "X".into(),
            parts: vec![PartStyle {
                name: "directional".into(),
                base: vec![
                    StyleProp {
                        name: "padding".into(),
                        value: "8px".into(),
                    },
                    StyleProp {
                        name: "padding-left".into(),
                        value: "18px".into(),
                    },
                    StyleProp {
                        name: "padding-top".into(),
                        value: "6px".into(),
                    },
                    StyleProp {
                        name: "padding-right".into(),
                        value: "7px".into(),
                    },
                ],
                transitions: vec![],
                states: Vec::new(),
            }],
        };
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            LayoutNode {
                tag: "HostButton".into(),
                part_name: Some("directional".into()),
                props: vec![LayoutProp {
                    name: "label".into(),
                    value: LayoutPropValue::String("Edges".into()),
                }],
                children: vec![],
            },
        );

        let out = from_pipeline(&m, &l, &style).expect("emit ok").output;
        assert!(
            out.contains("padding: WidgetStatePropertyAll(const EdgeInsets.fromLTRB(18, 6, 7, 8))"),
            "directional padding did not reach the host button:\n{out}"
        );
    }

    #[test]
    fn ui49_slot_states_follow_model_order_and_reach_containers_and_buttons() {
        let m = component(
            "VariantCard",
            vec![
                slot(
                    "variant",
                    SlotType::OneOf(vec!["primary".into(), "danger".into()]),
                    true,
                ),
                slot(
                    "size",
                    SlotType::OneOf(vec!["regular".into(), "compact".into()]),
                    true,
                ),
            ],
            vec![],
        );
        let l = layout(
            "VariantCard",
            LayoutNode {
                tag: "Column".into(),
                part_name: Some("panel".into()),
                props: vec![],
                children: vec![LayoutNode {
                    tag: "HostButton".into(),
                    part_name: Some("button".into()),
                    props: vec![
                        LayoutProp {
                            name: "label".into(),
                            value: LayoutPropValue::String("Run".into()),
                        },
                        state_when("selected", "( selected )"),
                    ],
                    children: vec![],
                }],
            },
        );
        let style = StyleDef {
            component_name: "VariantCard".into(),
            parts: vec![
                PartStyle {
                    name: "panel".into(),
                    base: vec![StyleProp {
                        name: "background".into(),
                        value: "#222222".into(),
                    }],
                    transitions: vec![],
                    states: vec![mosstyle_compiler::StateStyle {
                        slot: Some("variant".into()),
                        slot_is_bool: false,
                        state: "danger".into(),
                        transitions: vec![],
                        props: vec![StyleProp {
                            name: "background".into(),
                            value: "#333333".into(),
                        }],
                    }],
                },
                PartStyle {
                    name: "button".into(),
                    base: vec![
                        StyleProp {
                            name: "background".into(),
                            value: "#111111".into(),
                        },
                        StyleProp {
                            name: "padding".into(),
                            value: "8px".into(),
                        },
                        StyleProp {
                            name: "padding-left".into(),
                            value: "12px".into(),
                        },
                    ],
                    transitions: vec![],
                    // Deliberately not model order: the emitted cascade must
                    // still follow variant, then size, then explicit state.
                    states: vec![
                        mosstyle_compiler::StateStyle {
                            slot: Some("size".into()),
                            slot_is_bool: false,
                            state: "compact".into(),
                            transitions: vec![],
                            props: vec![
                                StyleProp {
                                    name: "background".into(),
                                    value: "#ffaa00".into(),
                                },
                                StyleProp {
                                    name: "padding".into(),
                                    value: "4px".into(),
                                },
                            ],
                        },
                        mosstyle_compiler::StateStyle {
                            slot: Some("variant".into()),
                            slot_is_bool: false,
                            state: "danger".into(),
                            transitions: vec![],
                            props: vec![StyleProp {
                                name: "background".into(),
                                value: "#dc3545".into(),
                            }],
                        },
                        mosstyle_compiler::StateStyle {
                            slot: None,
                            slot_is_bool: false,
                            state: "selected".into(),
                            transitions: vec![],
                            props: vec![StyleProp {
                                name: "background".into(),
                                value: "#ffffff".into(),
                            }],
                        },
                    ],
                },
            ],
        };

        let out = from_pipeline(&m, &l, &style).expect("emit ok").output;
        assert!(
            out.contains("_mosaicTruthy(( (variant == \"danger\") )) ? const Color(0xFF333333) : const Color(0xFF222222)"),
            "generic Column did not receive its slot-owned state:\n{out}"
        );
        let explicit = out
            .find("_mosaicTruthy(( ( selected ) )) ? const Color(0xFFFFFFFF)")
            .expect("explicit state must be the outermost button paint condition");
        let size = out[explicit..]
            .find("_mosaicTruthy(( (size == \"compact\") )) ? const Color(0xFFFFAA00)")
            .expect("size state must follow explicit state");
        let variant = out[explicit + size..]
            .find("_mosaicTruthy(( (variant == \"danger\") )) ? const Color(0xFFDC3545)")
            .expect("variant state must be the inner enum axis");
        assert!(variant > 0, "variant condition must follow size:\n{out}");
        assert!(
            out.contains("EdgeInsets.fromLTRB("),
            "directional base padding did not survive a state override:\n{out}"
        );
        let state_prefix = "_mosaicTruthy(( (size == \"compact\") )) ? 4 : ";
        assert_eq!(
            out.matches(&format!("{state_prefix}12")).count(),
            1,
            "left-edge base value did not survive the state fallback:\n{out}"
        );
        assert_eq!(
            out.matches(&format!("{state_prefix}8")).count(),
            3,
            "state shorthand did not override all four edges:\n{out}"
        );
    }

    // ── UI41, #12028 item 1: `elevation` -> native shadow ──────────────

    fn box_layout_with_part(part: &str) -> LayoutDef {
        layout(
            "X",
            LayoutNode {
                tag: "Box".into(),
                part_name: Some(part.into()),
                props: vec![],
                children: vec![LayoutNode {
                    tag: "Text".into(),
                    part_name: None,
                    props: vec![LayoutProp {
                        name: "content".into(),
                        value: LayoutPropValue::String("hi".into()),
                    }],
                    children: vec![],
                }],
            },
        )
    }

    #[test]
    fn box_with_elevation_raised_emits_box_shadow() {
        let style = StyleDef {
            component_name: "X".into(),
            parts: vec![PartStyle {
                name: "task-card".into(),
                base: vec![
                    StyleProp {
                        name: "box-shadow".into(),
                        value: "0 1px 2px rgba(60,45,25,.05), 0 4px 14px rgba(60,45,25,.05)".into(),
                    },
                    StyleProp {
                        name: "elevation".into(),
                        value: "raised".into(),
                    },
                    StyleProp {
                        name: "background".into(),
                        value: "#ffffff".into(),
                    },
                ],
                transitions: vec![],
                states: Vec::new(),
            }],
        };
        let m = component("X", vec![], vec![]);
        let l = box_layout_with_part("task-card");
        let out = from_pipeline(&m, &l, &style).unwrap().output;

        assert!(
            out.contains("boxShadow: [BoxShadow("),
            "missing boxShadow:\n{out}"
        );
        assert!(
            out.contains("blurRadius: 8, offset: const Offset(0, 4)"),
            "raised tier must use blur 8 / offset 4:\n{out}"
        );
        // The raw box-shadow CSS value never leaks into the shadow —
        // `elevation` is the only signal Flutter reads.
        assert!(!out.contains("rgba(60,45,25"), "got:\n{out}");
        assert!(
            dropped_style_properties(&m, &l, &style).is_empty(),
            "the native elevation output must consume its non-inset CSS companion"
        );
    }

    #[test]
    fn box_with_elevation_overlay_emits_deeper_shadow() {
        let style = StyleDef {
            component_name: "X".into(),
            parts: vec![PartStyle {
                name: "toast".into(),
                base: vec![
                    StyleProp {
                        name: "elevation".into(),
                        value: "overlay".into(),
                    },
                    StyleProp {
                        name: "background".into(),
                        value: "#ffffff".into(),
                    },
                ],
                transitions: vec![],
                states: Vec::new(),
            }],
        };
        let m = component("X", vec![], vec![]);
        let l = box_layout_with_part("toast");
        let out = from_pipeline(&m, &l, &style).unwrap().output;

        assert!(
            out.contains("blurRadius: 24, offset: const Offset(0, 16)"),
            "overlay tier must use blur 24 / offset 16:\n{out}"
        );
    }

    #[test]
    fn box_shadow_without_elevation_emits_no_box_shadow() {
        let style = StyleDef {
            component_name: "X".into(),
            parts: vec![PartStyle {
                name: "card".into(),
                base: vec![
                    StyleProp {
                        name: "box-shadow".into(),
                        value: "0 1px 2px rgba(0,0,0,.1)".into(),
                    },
                    StyleProp {
                        name: "background".into(),
                        value: "#ffffff".into(),
                    },
                ],
                transitions: vec![],
                states: Vec::new(),
            }],
        };
        let m = component("X", vec![], vec![]);
        let l = box_layout_with_part("card");
        let out = from_pipeline(&m, &l, &style).unwrap().output;

        assert!(!out.contains("boxShadow"), "got:\n{out}");
        let drops = dropped_style_properties(&m, &l, &style);
        assert_eq!(drops.len(), 1, "got: {drops:?}");
        assert_eq!(drops[0].name, "box-shadow");
    }

    #[test]
    fn inset_box_shadow_alongside_elevation_still_shadows_from_elevation_only() {
        // The theme-toggle moon-icon `inset` hack: `elevation` is the only
        // signal read, so an `inset` box-shadow value alongside a real
        // `elevation` declaration behaves identically to any other
        // box-shadow value -- it's ignored, not specially detected.
        let style = StyleDef {
            component_name: "X".into(),
            parts: vec![PartStyle {
                name: "moon".into(),
                base: vec![
                    StyleProp {
                        name: "box-shadow".into(),
                        value: "5px -5px 0 0 #000 inset".into(),
                    },
                    StyleProp {
                        name: "elevation".into(),
                        value: "raised".into(),
                    },
                ],
                transitions: vec![],
                states: Vec::new(),
            }],
        };
        let m = component("X", vec![], vec![]);
        let l = box_layout_with_part("moon");
        let out = from_pipeline(&m, &l, &style).unwrap().output;

        assert!(
            out.contains("blurRadius: 8, offset: const Offset(0, 4)"),
            "got:\n{out}"
        );
        let drops = dropped_style_properties(&m, &l, &style);
        assert_eq!(drops.len(), 1, "got: {drops:?}");
        assert_eq!(drops[0].name, "box-shadow");
    }

    /// #12028 item 1's XAML PR found a real gap: `Row`/`Column` never
    /// wired up elevation at all in an early pass. Flutter's `Row`/
    /// `Column`/`Stack` have NO decoration mechanism of their own (unlike
    /// `Box` -> `Container`), so elevation must wrap them in a real
    /// `Container` -- this test locks in that the wrapping actually
    /// happens, not assumed to inherit `Box`'s wiring for free.
    #[test]
    fn row_with_elevation_wraps_in_container_with_box_shadow() {
        let style = StyleDef {
            component_name: "Header".into(),
            parts: vec![PartStyle {
                name: "toolbar".into(),
                base: vec![StyleProp {
                    name: "elevation".into(),
                    value: "raised".into(),
                }],
                transitions: vec![],
                states: Vec::new(),
            }],
        };
        let l = layout(
            "Header",
            LayoutNode {
                tag: "Row".into(),
                part_name: Some("toolbar".into()),
                props: vec![],
                children: vec![LayoutNode {
                    tag: "Text".into(),
                    part_name: None,
                    props: vec![LayoutProp {
                        name: "content".into(),
                        value: LayoutPropValue::String("hi".into()),
                    }],
                    children: vec![],
                }],
            },
        );
        let out = from_pipeline(&component("Header", vec![], vec![]), &l, &style)
            .unwrap()
            .output;

        assert!(
            out.contains("Container("),
            "elevation-only Row must be wrapped in a Container:\n{out}"
        );
        assert!(out.contains("boxShadow: [BoxShadow("), "got:\n{out}");
        assert!(out.contains("child: Row("), "got:\n{out}");
    }

    /// mosaic-emit-flutter issue #13429: a `Column` with an explicit
    /// `width` (e.g. the app-shell `rail` sidebar) must carry that width
    /// into the generated Dart, or a `Row`'s unbounded-width sizing of its
    /// non-flex children propagates straight through the unsized `Column`
    /// and crashes any `Expanded` further down the subtree.
    #[test]
    fn column_with_width_wraps_in_sized_box_carrying_width() {
        let style = StyleDef {
            component_name: "Shell".into(),
            parts: vec![PartStyle {
                name: "rail".into(),
                base: vec![StyleProp {
                    name: "width".into(),
                    value: "236px".into(),
                }],
                transitions: vec![],
                states: Vec::new(),
            }],
        };
        let l = layout(
            "Shell",
            LayoutNode {
                tag: "Column".into(),
                part_name: Some("rail".into()),
                props: vec![],
                children: vec![text_node("nav")],
            },
        );
        let out = from_pipeline(&component("Shell", vec![], vec![]), &l, &style)
            .unwrap()
            .output;

        assert!(
            out.contains("SizedBox(") && out.contains("width: 236"),
            "width-only Column must be wrapped in a SizedBox carrying the width:\n{out}"
        );
        assert!(out.contains("child: Column("), "got:\n{out}");
        // No BoxDecoration needed here — `flutter analyze`'s
        // `sized_box_for_whitespace` lint prefers `SizedBox` over
        // `Container` when there's no decoration to attach.
        assert!(!out.contains("Container("), "got:\n{out}");
    }

    /// A part carrying BOTH `width` and `elevation` (a real, if rarer,
    /// combination) still needs `Container` — `SizedBox` has no
    /// `decoration:` slot for the box shadow.
    #[test]
    fn column_with_width_and_elevation_wraps_in_container_not_sized_box() {
        let style = StyleDef {
            component_name: "Shell".into(),
            parts: vec![PartStyle {
                name: "card".into(),
                base: vec![
                    StyleProp {
                        name: "width".into(),
                        value: "200px".into(),
                    },
                    StyleProp {
                        name: "elevation".into(),
                        value: "raised".into(),
                    },
                ],
                transitions: vec![],
                states: Vec::new(),
            }],
        };
        let l = layout(
            "Shell",
            LayoutNode {
                tag: "Column".into(),
                part_name: Some("card".into()),
                props: vec![],
                children: vec![text_node("hi")],
            },
        );
        let out = from_pipeline(&component("Shell", vec![], vec![]), &l, &style)
            .unwrap()
            .output;

        assert!(
            out.contains("Container(") && out.contains("width: 200"),
            "width+elevation Column must use Container, not SizedBox:\n{out}"
        );
        assert!(out.contains("boxShadow: [BoxShadow("), "got:\n{out}");
    }

    /// mosaic-emit-flutter issue #13429 (real-toolchain follow-up): a
    /// percentage `width` (e.g. TaskApp's real `title-block` part, `width:
    /// 100%`) has no fixed pixel translation inside a `Row`/`Column`
    /// wrapper and must NOT collapse to `SizedBox(width: 0, ...)` — that
    /// zeroes the subtree's width and overflows its own children. It
    /// should be silently skipped, leaving the child to size itself as it
    /// always did before this wrapper existed.
    #[test]
    fn column_with_percent_width_does_not_collapse_to_zero_width_sized_box() {
        let style = StyleDef {
            component_name: "Shell".into(),
            parts: vec![PartStyle {
                name: "title-block".into(),
                base: vec![StyleProp {
                    name: "width".into(),
                    value: "100%".into(),
                }],
                transitions: vec![],
                states: Vec::new(),
            }],
        };
        let l = layout(
            "Shell",
            LayoutNode {
                tag: "Column".into(),
                part_name: Some("title-block".into()),
                props: vec![],
                children: vec![text_node("title")],
            },
        );
        let out = from_pipeline(&component("Shell", vec![], vec![]), &l, &style)
            .unwrap()
            .output;

        assert!(!out.contains("SizedBox("), "got:\n{out}");
        assert!(!out.contains("width: 0"), "got:\n{out}");
        assert!(out.contains("Column("), "got:\n{out}");
    }

    /// mosaic-emit-flutter issue #13429: a plain (non-conditional) direct
    /// `Row` child with `flex-grow` must be wrapped in `Expanded`, or the
    /// declared flex is silently dropped and the sibling relies on
    /// undefined shrink-to-content sizing instead.
    #[test]
    fn plain_direct_row_child_with_flex_grow_wraps_in_expanded() {
        let style = StyleDef {
            component_name: "Shell".into(),
            parts: vec![PartStyle {
                name: "main".into(),
                base: vec![StyleProp {
                    name: "flex-grow".into(),
                    value: "1".into(),
                }],
                transitions: vec![],
                states: Vec::new(),
            }],
        };
        let l = layout(
            "Shell",
            LayoutNode {
                tag: "Row".into(),
                part_name: None,
                props: vec![],
                children: vec![
                    text_node("rail"),
                    LayoutNode {
                        tag: "Column".into(),
                        part_name: Some("main".into()),
                        props: vec![],
                        children: vec![text_node("content")],
                    },
                ],
            },
        );
        let out = from_pipeline(&component("Shell", vec![], vec![]), &l, &style)
            .unwrap()
            .output;

        assert!(
            out.contains("Expanded(flex: 1, child:") && out.contains("Column("),
            "flex-grow direct Row child must be wrapped in Expanded:\n{out}"
        );
    }

    /// A `flex-grow` declared on a direct child of the bounded root Column
    /// lowers to `Expanded`, just as it does for a bounded Row.
    #[test]
    fn flex_grow_on_bounded_column_child_is_wrapped_in_expanded() {
        let style = StyleDef {
            component_name: "Shell".into(),
            parts: vec![PartStyle {
                name: "inner".into(),
                base: vec![StyleProp {
                    name: "flex-grow".into(),
                    value: "1".into(),
                }],
                transitions: vec![],
                states: Vec::new(),
            }],
        };
        let l = layout(
            "Shell",
            LayoutNode {
                tag: "Column".into(),
                part_name: None,
                props: vec![],
                children: vec![LayoutNode {
                    tag: "Column".into(),
                    part_name: Some("inner".into()),
                    props: vec![],
                    children: vec![text_node("content")],
                }],
            },
        );
        let out = from_pipeline(&component("Shell", vec![], vec![]), &l, &style)
            .unwrap()
            .output;

        assert!(out.contains("Expanded(flex: 1, child:"), "got:\n{out}");
    }

    /// `HostButton` should use Flutter's native, first-class Material
    /// `ButtonStyle.elevation` (a real depth-scaling shadow, verified via
    /// a real widget-test golden render) rather than a `BoxShadow` hack.
    #[test]
    fn host_button_with_elevation_uses_native_button_style_elevation() {
        let style = StyleDef {
            component_name: "X".into(),
            parts: vec![PartStyle {
                name: "danger".into(),
                base: vec![
                    StyleProp {
                        name: "background".into(),
                        value: "#f87171".into(),
                    },
                    StyleProp {
                        name: "elevation".into(),
                        value: "raised".into(),
                    },
                ],
                transitions: vec![],
                states: Vec::new(),
            }],
        };
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            LayoutNode {
                tag: "HostButton".into(),
                part_name: Some("danger".into()),
                props: vec![LayoutProp {
                    name: "label".into(),
                    value: LayoutPropValue::String("Delete".into()),
                }],
                children: vec![],
            },
        );
        let out = from_pipeline(&m, &l, &style).unwrap().output;

        assert!(
            out.contains("elevation: WidgetStatePropertyAll(4.0)"),
            "missing native ButtonStyle elevation:\n{out}"
        );
        assert!(
            !out.contains("boxShadow"),
            "HostButton must use native elevation, not BoxShadow:\n{out}"
        );
    }

    /// `HostDraggable` delegates its body straight to `emit_container(node,
    /// "Container", ...)`, reading `node.part_name` directly -- elevation
    /// should flow through for free with no HostDraggable-specific wiring
    /// (unlike XAML, which hit a real XamlCompiler bug on this exact
    /// primitive and needed a workaround).
    #[test]
    fn host_draggable_with_elevation_gets_shadow_via_container_delegation() {
        let style = StyleDef {
            component_name: "Board".into(),
            parts: vec![PartStyle {
                name: "board-card".into(),
                base: vec![
                    StyleProp {
                        name: "background".into(),
                        value: "#ffffff".into(),
                    },
                    StyleProp {
                        name: "elevation".into(),
                        value: "raised".into(),
                    },
                ],
                transitions: vec![],
                states: Vec::new(),
            }],
        };
        let l = layout(
            "Board",
            LayoutNode {
                tag: "HostDraggable".into(),
                part_name: Some("board-card".into()),
                props: vec![LayoutProp {
                    name: "drag-key".into(),
                    value: LayoutPropValue::String("card-1".into()),
                }],
                children: vec![LayoutNode {
                    tag: "Text".into(),
                    part_name: None,
                    props: vec![LayoutProp {
                        name: "content".into(),
                        value: LayoutPropValue::String("hi".into()),
                    }],
                    children: vec![],
                }],
            },
        );
        let out = from_pipeline(&component("Board", vec![], vec![]), &l, &style)
            .unwrap()
            .output;

        assert!(out.contains("boxShadow: [BoxShadow("), "got:\n{out}");
    }

    #[test]
    fn host_button_disabled_true_disables_onpressed() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "HostButton",
                vec![LayoutProp {
                    name: "disabled".into(),
                    value: LayoutPropValue::Keyword("true".into()),
                }],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            r.output.contains("onPressed: null"),
            "expected `onPressed: null` for disabled, got:\n{}",
            r.output
        );
    }

    #[test]
    fn host_button_disabled_slot_controls_onpressed() {
        let m = component(
            "BrowserChrome",
            vec![slot("back-disabled", SlotType::Bool, true)],
            vec![emit("onBack", vec![])],
        );
        let l = layout(
            "BrowserChrome",
            node_with(
                "HostButton",
                vec![
                    LayoutProp {
                        name: "disabled".into(),
                        value: LayoutPropValue::SlotRef("back-disabled".into()),
                    },
                    LayoutProp {
                        name: "onClick".into(),
                        value: LayoutPropValue::EmitRef("onBack".into()),
                    },
                ],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("BrowserChrome")).unwrap();
        assert!(
            r.output.contains(
                "onPressed: _mosaicTruthy(backDisabled) ? null : () => dispatch(BrowserChromeEventBack())"
            ),
            "slot-backed disabled state must control the native button:\n{}",
            r.output
        );
    }

    // ----- HostInput with placeholder + slot value ---------------------

    #[test]
    fn host_input_with_placeholder_emits_input_decoration() {
        let m = component("X", vec![slot("formula", SlotType::Text, true)], vec![]);
        let l = layout(
            "X",
            node_with(
                "HostInput",
                vec![
                    LayoutProp {
                        name: "value".into(),
                        value: LayoutPropValue::SlotRef("formula".into()),
                    },
                    LayoutProp {
                        name: "placeholder".into(),
                        value: LayoutPropValue::String("Type a formula".into()),
                    },
                ],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        let out = &r.output;
        assert!(out.contains("TextField("));
        assert!(out.contains("value: formula,"));
        assert!(out.contains("controller: mosaicController,"));
        assert!(out.contains("hintText: \"Type a formula\""));
    }

    /// A bound placeholder is the `InputDecoration`'s `hintText`, for both
    /// `HostInput` and the legacy `Input`, single- and multi-line. This read
    /// string literals only, so `placeholder : slot: x` (every toolkit
    /// `Input`, the note-type editor's card templates) showed no hint, and
    /// the degradation report said nothing.
    #[test]
    fn text_field_bound_placeholder_is_the_hint_text() {
        let m = component(
            "X",
            vec![slot("front-template-placeholder", SlotType::Text, true)],
            vec![],
        );
        for tag in ["HostInput", "Input"] {
            for multiline in [false, true] {
                for (value, expected) in [
                    (
                        LayoutPropValue::SlotRef("front-template-placeholder".into()),
                        "hintText: frontTemplatePlaceholder",
                    ),
                    (LayoutPropValue::Keyword("hint".into()), "hintText: hint"),
                    (
                        LayoutPropValue::Expr("( hints[0] )".into()),
                        "hintText: ( hints[0] )",
                    ),
                ] {
                    let mut props = vec![LayoutProp {
                        name: "placeholder".into(),
                        value,
                    }];
                    if multiline {
                        props.push(LayoutProp {
                            name: "multiline".into(),
                            value: LayoutPropValue::Keyword("true".into()),
                        });
                    }
                    let l = layout("X", node_with(tag, props, vec![]));
                    let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
                    assert!(
                        out.contains(expected),
                        "{tag} multiline={multiline}: expected {expected} in:\n{out}"
                    );
                }
            }
        }
    }

    /// A slot name that is not a Dart identifier is refused loudly, never
    /// spliced into the decoration.
    #[test]
    fn text_field_placeholder_unsafe_slot_name_is_rejected() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "HostInput",
                vec![LayoutProp {
                    name: "placeholder".into(),
                    value: LayoutPropValue::SlotRef("x), evil(".into()),
                }],
                vec![],
            ),
        );
        let err = from_pipeline(&m, &l, &empty_style("X")).unwrap_err();
        assert!(
            matches!(err, PipelineEmitError::UnsafeSlotName(_)),
            "got {err:?}"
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
                "label: \"Task name\"",
            ),
            (
                LayoutPropValue::SlotRef("spoken-title".into()),
                "label: spokenTitle",
            ),
        ] {
            let l = layout(
                "X",
                node_with(
                    "HostInput",
                    vec![LayoutProp {
                        name: "a11y-label".into(),
                        value,
                    }],
                    vec![],
                ),
            );
            let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
            assert!(
                out.contains("Semantics("),
                "expected semantics wrapper:\n{out}"
            );
            assert!(out.contains(expected), "expected {expected} in:\n{out}");
            assert!(
                out.contains("textField: true"),
                "expected text-field role:\n{out}"
            );
        }
    }

    #[test]
    fn host_input_lowers_read_only_slot_and_commit_event() {
        let m = component(
            "BrowserChrome",
            vec![
                slot("address", SlotType::Text, true),
                slot("navigation-disabled", SlotType::Bool, true),
            ],
            vec![emit("onNavigate", vec![])],
        );
        let l = layout(
            "BrowserChrome",
            node_with(
                "HostInput",
                vec![
                    LayoutProp {
                        name: "value".into(),
                        value: LayoutPropValue::SlotRef("address".into()),
                    },
                    LayoutProp {
                        name: "read-only".into(),
                        value: LayoutPropValue::SlotRef("navigation-disabled".into()),
                    },
                    LayoutProp {
                        name: "onCommit".into(),
                        value: LayoutPropValue::EmitRef("onNavigate".into()),
                    },
                ],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("BrowserChrome")).unwrap();
        assert!(r
            .output
            .contains("readOnly: _mosaicTruthy(navigationDisabled)"));
        assert!(r
            .output
            .contains("onSubmitted: (value) => dispatch(BrowserChromeEventNavigate())"));
    }

    #[test]
    fn host_input_commit_supplies_required_text_payload() {
        let m = component(
            "Editor",
            vec![slot("body", SlotType::Text, true)],
            vec![emit(
                "onCommit",
                vec![EmitParam {
                    name: "value".into(),
                    r#type: EmitPayloadType::Text,
                }],
            )],
        );
        let l = layout(
            "Editor",
            node_with(
                "HostInput",
                vec![
                    LayoutProp {
                        name: "value".into(),
                        value: LayoutPropValue::SlotRef("body".into()),
                    },
                    LayoutProp {
                        name: "onCommit".into(),
                        value: LayoutPropValue::EmitRef("onCommit".into()),
                    },
                ],
                vec![],
            ),
        );
        let output = from_pipeline(&m, &l, &empty_style("Editor"))
            .expect("emit input with commit payload")
            .output;
        assert!(
            output.contains("onSubmitted: (value) => dispatch(EditorEventCommit(value: value))")
        );
    }

    #[test]
    fn host_input_directly_inside_row_receives_finite_width() {
        let m = component(
            "BrowserChrome",
            vec![slot("address", SlotType::Text, true)],
            vec![],
        );
        let l = layout(
            "BrowserChrome",
            node_with(
                "Row",
                vec![],
                vec![node_with(
                    "HostInput",
                    vec![LayoutProp {
                        name: "value".into(),
                        value: LayoutPropValue::SlotRef("address".into()),
                    }],
                    vec![],
                )],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("BrowserChrome")).unwrap();
        assert!(
            r.output.contains("Expanded(") && r.output.contains("child: _MosaicInputController("),
            "a direct Row input must be flex-constrained:\n{}",
            r.output
        );

        let mut styled_layout = l.clone();
        styled_layout.root.children[0].part_name = Some("address".into());
        let style = StyleDef {
            component_name: "BrowserChrome".into(),
            parts: vec![PartStyle {
                name: "address".into(),
                base: vec![StyleProp {
                    name: "flex-grow".into(),
                    value: "2".into(),
                }],
                transitions: vec![],
                states: vec![],
            }],
        };
        let styled = from_pipeline(&m, &styled_layout, &style).unwrap().output;
        assert_eq!(styled.matches("Expanded(").count(), 1, "{styled}");
        assert!(styled.contains("Expanded(flex: 2, child:"), "{styled}");
    }

    #[test]
    fn fixed_leaf_widths_wrap_leaves_and_row_percentages_become_flex_shares() {
        fn styled_leaf(tag: &str, part: &str, prop_name: &str, value: &str) -> LayoutNode {
            LayoutNode {
                tag: tag.into(),
                part_name: Some(part.into()),
                props: vec![LayoutProp {
                    name: prop_name.into(),
                    value: LayoutPropValue::String(value.into()),
                }],
                children: vec![],
            }
        }

        fn width_part(name: &str, value: &str) -> PartStyle {
            PartStyle {
                name: name.into(),
                base: vec![StyleProp {
                    name: "width".into(),
                    value: value.into(),
                }],
                transitions: vec![],
                states: vec![],
            }
        }

        let m = component("LeafWidths", vec![], vec![]);
        let l = layout(
            "LeafWidths",
            node_with(
                "Row",
                vec![],
                vec![
                    styled_leaf("Text", "timeline-name", "content", "Task"),
                    styled_leaf("HostInput", "checklist-input", "value", ""),
                    styled_leaf("HostButton", "theme-toggle", "label", "Theme"),
                    styled_leaf("Text", "calendar-day", "content", "Mon"),
                ],
            ),
        );
        let s = StyleDef {
            component_name: "LeafWidths".into(),
            parts: vec![
                width_part("timeline-name", "150"),
                width_part("checklist-input", "220px"),
                width_part("theme-toggle", "34"),
                width_part("calendar-day", "14.2857%"),
            ],
        };

        let out = from_pipeline(&m, &l, &s)
            .expect("fixed leaf widths emit")
            .output;
        assert!(
            out.contains("width: 150,") && out.contains("child: Text(\"Task\")"),
            "fixed Text width must wrap the emitted widget:\n{out}"
        );
        assert!(
            out.contains("width: 220,") && out.contains("child: _MosaicInputController("),
            "fixed HostInput width must replace the Row's Expanded fallback:\n{out}"
        );
        assert!(
            out.contains("width: 34,") && out.contains("child: ElevatedButton("),
            "fixed HostButton width must wrap the emitted widget:\n{out}"
        );
        assert_eq!(out.matches("Expanded(").count(), 1, "got:\n{out}");
        assert!(
            out.contains("Expanded(flex: 142857, child:") && out.contains("Text(\"Mon\")"),
            "the parsed seventh-width must become the Row child's flex share:\n{out}"
        );
        assert!(
            !out.contains("width: 0"),
            "percentage width collapsed:\n{out}"
        );

        assert!(
            dropped_style_properties(&m, &l, &s).is_empty(),
            "the Row owns every valid width declaration"
        );
    }

    #[test]
    fn invalid_or_unbounded_row_percentages_remain_reported() {
        fn percentage_text(part: &str) -> LayoutNode {
            LayoutNode {
                tag: "Text".into(),
                part_name: Some(part.into()),
                props: vec![LayoutProp {
                    name: "content".into(),
                    value: LayoutPropValue::String("day".into()),
                }],
                children: vec![],
            }
        }

        fn width_part(name: &str, value: &str) -> PartStyle {
            PartStyle {
                name: name.into(),
                base: vec![StyleProp {
                    name: "width".into(),
                    value: value.into(),
                }],
                transitions: vec![],
                states: vec![],
            }
        }

        let m = component("PercentSafety", vec![], vec![]);
        let l = layout(
            "PercentSafety",
            node_with(
                "Row",
                vec![],
                vec![
                    percentage_text("invalid"),
                    node_with("Row", vec![], vec![percentage_text("unbounded")]),
                ],
            ),
        );
        let s = StyleDef {
            component_name: "PercentSafety".into(),
            parts: vec![
                width_part("invalid", "150%"),
                width_part("unbounded", "14.2857%"),
            ],
        };

        let out = from_pipeline(&m, &l, &s)
            .expect("percentages decline safely")
            .output;
        assert!(!out.contains("150%") && !out.contains("142857"), "{out}");
        let dropped = dropped_style_properties(&m, &l, &s);
        assert_eq!(
            dropped
                .iter()
                .map(|drop| (drop.part.as_str(), drop.name.as_str()))
                .collect::<Vec<_>>(),
            vec![("invalid", "width"), ("unbounded", "width")]
        );
    }

    #[test]
    fn wrapping_row_spreads_fractionally_sized_for_children() {
        let m = component(
            "Calendar",
            vec![slot(
                "cells",
                SlotType::List(Box::new(ListInnerType::Text)),
                true,
            )],
            vec![],
        );
        let mut cell = node_with("Column", vec![], vec![text_node("day")]);
        cell.part_name = Some("calendar-cell".into());
        let cells = for_node(
            LayoutPropValue::SlotRef("cells".into()),
            "cell",
            Some("ci"),
            vec![cell],
        );
        let mut grid = node_with("Row", vec![], vec![cells]);
        grid.part_name = Some("calendar-grid".into());
        let l = layout("Calendar", grid);
        let s = StyleDef {
            component_name: "Calendar".into(),
            parts: vec![
                PartStyle {
                    name: "calendar-grid".into(),
                    base: vec![
                        StyleProp {
                            name: "flex-wrap".into(),
                            value: "\"wrap\"".into(),
                        },
                        StyleProp {
                            name: "gap".into(),
                            value: "\"8\"".into(),
                        },
                    ],
                    transitions: vec![],
                    states: vec![],
                },
                PartStyle {
                    name: "calendar-cell".into(),
                    base: vec![StyleProp {
                        name: "width".into(),
                        value: "\"14.2857%\"".into(),
                    }],
                    transitions: vec![],
                    states: vec![],
                },
            ],
        };

        let out = from_pipeline(&m, &l, &s)
            .expect("wrapping calendar emits")
            .output;
        assert!(out.contains("Wrap("), "{out}");
        assert!(out.contains("spacing: 8"), "{out}");
        assert!(out.contains("runSpacing: 8"), "{out}");
        assert!(!out.contains("_mosaicWithGap"), "{out}");
        assert!(out.contains("...cells.map((_)"), "{out}");
        assert!(
            out.contains("FractionallySizedBox(") && out.contains("widthFactor: 0.142857"),
            "{out}"
        );
        assert_eq!(out.matches("FractionallySizedBox(").count(), 1, "{out}");
        assert!(dropped_style_properties(&m, &l, &s).is_empty());
    }

    #[test]
    fn fill_width_leaf_widgets_use_bounded_sized_boxes_or_single_row_expanded() {
        fn styled_leaf(tag: &str, part: &str, prop_name: &str, value: &str) -> LayoutNode {
            LayoutNode {
                tag: tag.into(),
                part_name: Some(part.into()),
                props: vec![LayoutProp {
                    name: prop_name.into(),
                    value: LayoutPropValue::String(value.into()),
                }],
                children: vec![],
            }
        }

        fn fill_part(name: &str) -> PartStyle {
            PartStyle {
                name: name.into(),
                base: vec![StyleProp {
                    name: "width".into(),
                    value: "100%".into(),
                }],
                transitions: vec![],
                states: vec![],
            }
        }

        let m = component("FillWidths", vec![], vec![]);
        let l = layout(
            "FillWidths",
            node_with(
                "Column",
                vec![],
                vec![
                    node_with(
                        "Column",
                        vec![],
                        vec![
                            styled_leaf("Text", "column-text", "content", "Task"),
                            styled_leaf("HostInput", "column-input", "value", ""),
                            styled_leaf("HostButton", "column-button", "label", "Save"),
                        ],
                    ),
                    node_with(
                        "Row",
                        vec![],
                        vec![
                            styled_leaf("Text", "row-text", "content", "Task"),
                            styled_leaf("HostInput", "row-input", "value", ""),
                            styled_leaf("HostButton", "row-button", "label", "Save"),
                        ],
                    ),
                ],
            ),
        );
        let s = StyleDef {
            component_name: "FillWidths".into(),
            parts: [
                "column-text",
                "column-input",
                "column-button",
                "row-text",
                "row-input",
                "row-button",
            ]
            .into_iter()
            .map(fill_part)
            .collect(),
        };

        let out = from_pipeline(&m, &l, &s)
            .expect("fill-width leaves emit")
            .output;
        assert_eq!(
            out.matches("width: double.infinity,").count(),
            3,
            "bounded Column leaves must fill through SizedBox:\n{out}"
        );
        assert_eq!(
            out.matches("Expanded(child:").count(),
            3,
            "direct Row leaves must each receive one Expanded:\n{out}"
        );
        assert_eq!(
            out.matches("Expanded(").count(),
            3,
            "HostInput must not add a nested Expanded:\n{out}"
        );
        assert!(
            !out.contains("Flexible(child:"),
            "fill-width Text must use tight Row constraints:\n{out}"
        );
        assert!(
            dropped_style_properties(&m, &l, &s).is_empty(),
            "all six bounded fill widths should be represented"
        );
    }

    #[test]
    fn fill_width_with_flex_grow_reuses_the_single_expanded_wrapper() {
        let m = component("FillFlex", vec![], vec![]);
        let l = layout(
            "FillFlex",
            node_with(
                "Row",
                vec![],
                vec![LayoutNode {
                    tag: "HostInput".into(),
                    part_name: Some("input".into()),
                    props: vec![LayoutProp {
                        name: "value".into(),
                        value: LayoutPropValue::String(String::new()),
                    }],
                    children: vec![],
                }],
            ),
        );
        let s = StyleDef {
            component_name: "FillFlex".into(),
            parts: vec![PartStyle {
                name: "input".into(),
                base: vec![
                    StyleProp {
                        name: "width".into(),
                        value: "100%".into(),
                    },
                    StyleProp {
                        name: "flex-grow".into(),
                        value: "2".into(),
                    },
                ],
                transitions: vec![],
                states: vec![],
            }],
        };

        let out = from_pipeline(&m, &l, &s)
            .expect("fill width plus flex-grow emits")
            .output;
        assert_eq!(out.matches("Expanded(").count(), 1, "got:\n{out}");
        assert!(out.contains("Expanded(flex: 2, child:"), "got:\n{out}");
        assert!(
            dropped_style_properties(&m, &l, &s).is_empty(),
            "the shared Expanded represents both declarations"
        );
    }

    #[test]
    fn conditional_fill_width_buttons_share_one_row_expanded() {
        let button = |part: &str, label: &str| LayoutNode {
            tag: "HostButton".into(),
            part_name: Some(part.into()),
            props: vec![LayoutProp {
                name: "label".into(),
                value: LayoutPropValue::String(label.into()),
            }],
            children: vec![],
        };
        let fill_part = |name: &str| PartStyle {
            name: name.into(),
            base: vec![StyleProp {
                name: "width".into(),
                value: "100%".into(),
            }],
            transitions: vec![],
            states: vec![],
        };
        let m = component(
            "ConditionalFill",
            vec![slot("selected", SlotType::Bool, true)],
            vec![],
        );
        let l = layout(
            "ConditionalFill",
            node_with(
                "Row",
                vec![],
                vec![
                    if_node(
                        LayoutPropValue::SlotRef("selected".into()),
                        vec![button("selected", "Selected")],
                    ),
                    else_node(vec![button("available", "Available")]),
                ],
            ),
        );
        let s = StyleDef {
            component_name: "ConditionalFill".into(),
            parts: vec![fill_part("selected"), fill_part("available")],
        };

        let out = from_pipeline(&m, &l, &s)
            .expect("conditional fill-width buttons emit")
            .output;
        assert_eq!(out.matches("Expanded(").count(), 1, "got:\n{out}");
        assert!(
            out.contains("Expanded(child: (_mosaicTruthy(selected)) ?"),
            "got:\n{out}"
        );
        assert!(!out.contains("Flexible(child:"), "got:\n{out}");
        assert!(dropped_style_properties(&m, &l, &s).is_empty());
    }

    #[test]
    fn text_and_button_alignment_lower_supported_values_but_report_unknown_ones() {
        fn aligned_part(name: &str, value: &str) -> PartStyle {
            PartStyle {
                name: name.into(),
                base: vec![StyleProp {
                    name: "text-align".into(),
                    value: value.into(),
                }],
                transitions: vec![],
                states: vec![],
            }
        }

        let m = component("AlignedLeaves", vec![], vec![]);
        let l = layout(
            "AlignedLeaves",
            node_with(
                "Column",
                vec![],
                vec![
                    LayoutNode {
                        tag: "Text".into(),
                        part_name: Some("weekday".into()),
                        props: vec![LayoutProp {
                            name: "content".into(),
                            value: LayoutPropValue::String("Sun".into()),
                        }],
                        children: vec![],
                    },
                    LayoutNode {
                        tag: "HostButton".into(),
                        part_name: Some("project".into()),
                        props: vec![LayoutProp {
                            name: "label".into(),
                            value: LayoutPropValue::String("Inbox".into()),
                        }],
                        children: vec![],
                    },
                    LayoutNode {
                        tag: "Text".into(),
                        part_name: Some("summary".into()),
                        props: vec![LayoutProp {
                            name: "content".into(),
                            value: LayoutPropValue::String("Summary".into()),
                        }],
                        children: vec![],
                    },
                    LayoutNode {
                        tag: "HostButton".into(),
                        part_name: Some("directional".into()),
                        props: vec![LayoutProp {
                            name: "label".into(),
                            value: LayoutPropValue::String("Back".into()),
                        }],
                        children: vec![],
                    },
                    LayoutNode {
                        tag: "Text".into(),
                        part_name: Some("unknown".into()),
                        props: vec![LayoutProp {
                            name: "content".into(),
                            value: LayoutPropValue::String("Unknown".into()),
                        }],
                        children: vec![],
                    },
                ],
            ),
        );
        let s = StyleDef {
            component_name: "AlignedLeaves".into(),
            parts: vec![
                aligned_part("weekday", "center"),
                aligned_part("project", "left"),
                aligned_part("summary", "end"),
                aligned_part("directional", "start"),
                aligned_part("unknown", "justify"),
            ],
        };

        let out = from_pipeline(&m, &l, &s)
            .expect("supported leaf alignments emit")
            .output;
        assert!(
            out.contains("Text(\"Sun\", textAlign: TextAlign.center)"),
            "centered text must use Text.textAlign:\n{out}"
        );
        assert!(
            out.contains("alignment: Alignment.centerLeft"),
            "left-aligned button must use ButtonStyle.alignment:\n{out}"
        );
        assert!(
            out.contains("Text(\"Summary\", textAlign: TextAlign.end)"),
            "directional text alignment must stay directional:\n{out}"
        );
        assert!(
            out.contains("alignment: AlignmentDirectional.centerStart"),
            "directional button alignment must stay directional:\n{out}"
        );
        assert!(
            !out.contains("Text(\"Unknown\", textAlign:"),
            "unsupported text alignment must not be guessed:\n{out}"
        );

        let dropped = dropped_style_properties(&m, &l, &s);
        assert_eq!(
            dropped
                .iter()
                .map(|drop| (drop.part.as_str(), drop.name.as_str()))
                .collect::<Vec<_>>(),
            vec![("unknown", "text-align")],
            "unsupported alignment must remain visible to the audit"
        );
    }

    /// Regression: `HostInput { onChange: emit: onFormulaChange }`
    /// must lower to a real `dispatch(...)` call, not a literal
    /// `/* TODO: ... */` placeholder.  The dispatched event subclass
    /// is named `<Component>Event<Case>` to match the sealed-class
    /// hierarchy emitted at the top of the Dart file.  v0.1.0 of the
    /// emitter shipped the TODO directly in the output, breaking the
    /// VisiCalc Flutter demo at compile time.
    #[test]
    fn host_input_on_change_emits_real_dispatch_call() {
        let m = component(
            "FormulaBar",
            vec![slot("formula", SlotType::Text, true)],
            vec![],
        );
        let l = layout(
            "FormulaBar",
            node_with(
                "HostInput",
                vec![
                    LayoutProp {
                        name: "value".into(),
                        value: LayoutPropValue::SlotRef("formula".into()),
                    },
                    LayoutProp {
                        name: "onChange".into(),
                        value: LayoutPropValue::EmitRef("onFormulaChange".into()),
                    },
                ],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("FormulaBar")).unwrap();
        let out = &r.output;
        assert!(
            out.contains(
                "onChanged: (value) => dispatch(FormulaBarEventFormulaChange(value: value))"
            ),
            "expected real dispatch call in:\n{out}"
        );
        assert!(
            !out.contains("/* TODO"),
            "regenerated output should not contain TODO placeholders:\n{out}"
        );
    }

    // ----- HostCheckbox + HostRadio scaffolds --------------------------

    #[test]
    fn host_checkbox_with_checked_slot_emits_checkbox_widget() {
        let m = component("X", vec![slot("agreed", SlotType::Bool, true)], vec![]);
        let l = layout(
            "X",
            node_with(
                "HostCheckbox",
                vec![LayoutProp {
                    name: "checked".into(),
                    value: LayoutPropValue::SlotRef("agreed".into()),
                }],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            r.output.contains("Checkbox(value: agreed"),
            "expected `Checkbox(value: agreed`, got:\n{}",
            r.output
        );
    }

    #[test]
    fn host_checkbox_uses_declared_event_field_without_component_name_collision() {
        let m = component(
            "Checkbox",
            vec![slot("checked", SlotType::Bool, true)],
            vec![emit(
                "onChange",
                vec![EmitParam {
                    name: "checked".into(),
                    r#type: EmitPayloadType::Bool,
                }],
            )],
        );
        let l = layout(
            "Checkbox",
            node_with(
                "HostCheckbox",
                vec![
                    LayoutProp {
                        name: "checked".into(),
                        value: LayoutPropValue::SlotRef("checked".into()),
                    },
                    LayoutProp {
                        name: "onToggle".into(),
                        value: LayoutPropValue::EmitRef("onChange".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Checkbox"))
            .expect("emit Checkbox toolkit component")
            .output;
        assert!(out.contains("as material show Checkbox;"));
        assert!(out.contains("material.Checkbox(value: checked"));
        assert!(out.contains("dispatch(CheckboxEventChange(checked: v ?? false))"));
    }

    /// #13006 — `indeterminate: true` enables `tristate: true` and the
    /// checkbox's `value` collapses to a literal `null`.
    #[test]
    fn host_checkbox_indeterminate_true_emits_tristate_null_value() {
        let m = component("X", vec![slot("agreed", SlotType::Bool, true)], vec![]);
        let l = layout(
            "X",
            node_with(
                "HostCheckbox",
                vec![
                    LayoutProp {
                        name: "checked".into(),
                        value: LayoutPropValue::SlotRef("agreed".into()),
                    },
                    LayoutProp {
                        name: "indeterminate".into(),
                        value: LayoutPropValue::Keyword("true".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            out.contains("Checkbox(value: true ? null : agreed, tristate: true, onChanged:"),
            "expected tristate null-collapsing value, got:\n{out}"
        );
    }

    /// #13006 — `indeterminate: slot: mixed` also enables tristate, with
    /// the runtime slot deciding whether `value` resolves to `null`.
    #[test]
    fn host_checkbox_indeterminate_slot_emits_tristate_conditional_value() {
        let m = component(
            "X",
            vec![
                slot("agreed", SlotType::Bool, true),
                slot("mixed", SlotType::Bool, true),
            ],
            vec![],
        );
        let l = layout(
            "X",
            node_with(
                "HostCheckbox",
                vec![
                    LayoutProp {
                        name: "checked".into(),
                        value: LayoutPropValue::SlotRef("agreed".into()),
                    },
                    LayoutProp {
                        name: "indeterminate".into(),
                        value: LayoutPropValue::SlotRef("mixed".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            out.contains("Checkbox(value: mixed ? null : agreed, tristate: true, onChanged:"),
            "expected tristate conditional value, got:\n{out}"
        );
    }

    /// #13006 — `indeterminate: false` (the explicit opt-out) keeps the
    /// plain two-state `Checkbox` unchanged — no `tristate:` attribute.
    #[test]
    fn host_checkbox_indeterminate_false_keeps_plain_two_state() {
        let m = component("X", vec![slot("agreed", SlotType::Bool, true)], vec![]);
        let l = layout(
            "X",
            node_with(
                "HostCheckbox",
                vec![
                    LayoutProp {
                        name: "checked".into(),
                        value: LayoutPropValue::SlotRef("agreed".into()),
                    },
                    LayoutProp {
                        name: "indeterminate".into(),
                        value: LayoutPropValue::Keyword("false".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            out.contains("Checkbox(value: agreed, onChanged:"),
            "expected the plain two-state Checkbox to survive `indeterminate: false`, got:\n{out}"
        );
        assert!(
            !out.contains("tristate"),
            "expected no tristate attribute, got:\n{out}"
        );
    }

    #[test]
    fn host_radio_with_value_emits_radio_string_widget() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "HostRadio",
                vec![LayoutProp {
                    name: "value".into(),
                    value: LayoutPropValue::String("vanilla".into()),
                }],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            r.output.contains("Radio<String>(value: \"vanilla\""),
            "expected `Radio<String>(value: \"vanilla\"`, got:\n{}",
            r.output
        );
    }

    fn radio_node(checked_slot: &str, value: &str, group: &str) -> LayoutNode {
        node_with(
            "HostRadio",
            vec![
                LayoutProp {
                    name: "checked".into(),
                    value: LayoutPropValue::SlotRef(checked_slot.into()),
                },
                LayoutProp {
                    name: "value".into(),
                    value: LayoutPropValue::String(value.into()),
                },
                LayoutProp {
                    name: "group".into(),
                    value: LayoutPropValue::String(group.into()),
                },
            ],
            vec![],
        )
    }

    /// #13007 — 2 `HostRadio`s sharing a literal `group:` value get a
    /// synthesized shared `groupValue` chain: real native mutual
    /// exclusion via Flutter's `value == groupValue` semantics, no
    /// ancestor widget or SDK bump needed.
    #[test]
    fn host_radio_shared_group_synthesizes_group_value_chain() {
        let m = component(
            "X",
            vec![
                slot("suspend-selected", SlotType::Bool, true),
                slot("tag-only-selected", SlotType::Bool, true),
            ],
            vec![],
        );
        let radio1 = radio_node("suspend-selected", "suspend", "leech-action");
        let radio2 = radio_node("tag-only-selected", "tag-only", "leech-action");
        let l = layout("X", node_with("Row", vec![], vec![radio1, radio2]));
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        let expected_chain = "_mosaicTruthy(suspendSelected) ? \"suspend\" : (_mosaicTruthy(tagOnlySelected) ? \"tag-only\" : (null))";
        assert_eq!(
            out.matches(&format!("groupValue: {expected_chain}"))
                .count(),
            2,
            "expected both radios to share the same groupValue chain, got:\n{out}"
        );
    }

    /// #13007 — a lone `HostRadio` (no same-group sibling) keeps the
    /// pre-#13007 `groupValue: null` behavior — nothing to be
    /// exclusive with.
    #[test]
    fn host_radio_lone_group_member_keeps_null_group_value() {
        let m = component("X", vec![slot("selected", SlotType::Bool, true)], vec![]);
        let radio = radio_node("selected", "only", "leech-action");
        let l = layout("X", node_with("Row", vec![], vec![radio]));
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            out.contains("groupValue: null"),
            "expected the pre-#13007 null groupValue for a lone radio, got:\n{out}"
        );
    }

    /// #13007 — a `slot:`-bound group can't be bucketed at compile
    /// time, so it keeps the pre-#13007 direct-passthrough behavior
    /// even with a sibling present.
    #[test]
    fn host_radio_slot_bound_group_keeps_direct_passthrough() {
        let m = component(
            "X",
            vec![
                slot("a-selected", SlotType::Bool, true),
                slot("b-selected", SlotType::Bool, true),
                slot("shared-group", SlotType::Text, true),
            ],
            vec![],
        );
        let radio1 = node_with(
            "HostRadio",
            vec![
                LayoutProp {
                    name: "checked".into(),
                    value: LayoutPropValue::SlotRef("a-selected".into()),
                },
                LayoutProp {
                    name: "value".into(),
                    value: LayoutPropValue::String("a".into()),
                },
                LayoutProp {
                    name: "group".into(),
                    value: LayoutPropValue::SlotRef("shared-group".into()),
                },
            ],
            vec![],
        );
        let radio2 = node_with(
            "HostRadio",
            vec![
                LayoutProp {
                    name: "checked".into(),
                    value: LayoutPropValue::SlotRef("b-selected".into()),
                },
                LayoutProp {
                    name: "value".into(),
                    value: LayoutPropValue::String("b".into()),
                },
                LayoutProp {
                    name: "group".into(),
                    value: LayoutPropValue::SlotRef("shared-group".into()),
                },
            ],
            vec![],
        );
        let l = layout("X", node_with("Row", vec![], vec![radio1, radio2]));
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert_eq!(
            out.matches("groupValue: sharedGroup").count(),
            2,
            "expected the slot passed through directly for both radios, got:\n{out}"
        );
    }

    #[test]
    fn host_slider_lowers_native_range_steps_disabled_and_events() {
        let m = component(
            "Slider",
            vec![
                slot("value", SlotType::Number, true),
                slot("disabled", SlotType::Bool, true),
                slot("label", SlotType::Text, true),
                slot("step", SlotType::Number, true),
            ],
            vec![
                emit(
                    "onChange",
                    vec![EmitParam {
                        name: "value".into(),
                        r#type: EmitPayloadType::Number,
                    }],
                ),
                emit(
                    "onCommit",
                    vec![EmitParam {
                        name: "value".into(),
                        r#type: EmitPayloadType::Number,
                    }],
                ),
            ],
        );
        let l = layout(
            "Slider",
            node_with(
                "HostSlider",
                vec![
                    LayoutProp {
                        name: "value".into(),
                        value: LayoutPropValue::SlotRef("value".into()),
                    },
                    LayoutProp {
                        name: "min".into(),
                        value: LayoutPropValue::Number(0.0),
                    },
                    LayoutProp {
                        name: "max".into(),
                        value: LayoutPropValue::Number(100.0),
                    },
                    LayoutProp {
                        name: "step".into(),
                        value: LayoutPropValue::SlotRef("step".into()),
                    },
                    LayoutProp {
                        name: "disabled".into(),
                        value: LayoutPropValue::SlotRef("disabled".into()),
                    },
                    LayoutProp {
                        name: "a11y-label".into(),
                        value: LayoutPropValue::SlotRef("label".into()),
                    },
                    LayoutProp {
                        name: "onChange".into(),
                        value: LayoutPropValue::EmitRef("onChange".into()),
                    },
                    LayoutProp {
                        name: "onCommit".into(),
                        value: LayoutPropValue::EmitRef("onCommit".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Slider"))
            .expect("emit native Flutter slider")
            .output;

        assert!(out.contains("hide Checkbox, Radio, Slider, Tooltip"));
        assert!(out.contains("as material show Slider;"));
        assert!(out.contains("Semantics(label: label, child: material.Slider("));
        assert!(out.contains("value: (value).toDouble()"));
        assert!(out.contains("min: (0).toDouble()"));
        assert!(out.contains("max: (100).toDouble()"));
        assert!(out.contains("divisions: (step).toDouble() > 0 ?"));
        assert!(out.contains("/ (step).toDouble()).round()"));
        assert!(out.contains(
            "onChanged: _mosaicTruthy(disabled) ? null : (value) { dispatch(SliderEventChange(value: value)); }"
        ));
        assert!(out.contains(
            "onChangeEnd: _mosaicTruthy(disabled) ? null : (value) { dispatch(SliderEventCommit(value: value)); }"
        ));
    }

    #[test]
    fn host_slider_step_zero_is_continuous() {
        let m = component("Opacity", vec![], vec![]);
        let l = layout(
            "Opacity",
            node_with(
                "HostSlider",
                vec![
                    LayoutProp {
                        name: "value".into(),
                        value: LayoutPropValue::Number(0.5),
                    },
                    LayoutProp {
                        name: "min".into(),
                        value: LayoutPropValue::Number(0.0),
                    },
                    LayoutProp {
                        name: "max".into(),
                        value: LayoutPropValue::Number(1.0),
                    },
                    LayoutProp {
                        name: "step".into(),
                        value: LayoutPropValue::Number(0.0),
                    },
                    LayoutProp {
                        name: "a11y-label".into(),
                        value: LayoutPropValue::String("Opacity".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Opacity"))
            .expect("emit continuous Flutter slider")
            .output;
        let slider = out
            .lines()
            .find(|line| line.contains("material.Slider("))
            .expect("slider line");
        assert!(slider.contains("Semantics(label: \"Opacity\", child:"));
        assert!(slider.contains("onChanged: false ? null"));
        assert!(!slider.contains("divisions:"));
        assert!(!slider.contains("onChangeEnd:"));
    }

    #[test]
    fn host_drag_drop_emits_native_pointer_keyboard_and_semantics_runtime() {
        let m = component(
            "Board",
            vec![
                slot("drag-key", SlotType::Text, true),
                slot("drag-kind", SlotType::Text, true),
                slot("drag-label", SlotType::Text, true),
                slot("drag-disabled", SlotType::Bool, true),
                slot(
                    "accepted-kinds",
                    SlotType::List(Box::new(ListInnerType::Text)),
                    true,
                ),
                slot("drop-disabled", SlotType::Bool, true),
            ],
            vec![
                emit(
                    "onDragStart",
                    vec![
                        EmitParam {
                            name: "key".into(),
                            r#type: EmitPayloadType::Text,
                        },
                        EmitParam {
                            name: "kind".into(),
                            r#type: EmitPayloadType::Text,
                        },
                    ],
                ),
                emit(
                    "onDragEnd",
                    vec![
                        EmitParam {
                            name: "key".into(),
                            r#type: EmitPayloadType::Text,
                        },
                        EmitParam {
                            name: "kind".into(),
                            r#type: EmitPayloadType::Text,
                        },
                        EmitParam {
                            name: "dropped".into(),
                            r#type: EmitPayloadType::Bool,
                        },
                    ],
                ),
                emit(
                    "onDragEnter",
                    vec![
                        EmitParam {
                            name: "key".into(),
                            r#type: EmitPayloadType::Text,
                        },
                        EmitParam {
                            name: "kind".into(),
                            r#type: EmitPayloadType::Text,
                        },
                    ],
                ),
                emit(
                    "onDragLeave",
                    vec![
                        EmitParam {
                            name: "key".into(),
                            r#type: EmitPayloadType::Text,
                        },
                        EmitParam {
                            name: "kind".into(),
                            r#type: EmitPayloadType::Text,
                        },
                    ],
                ),
                emit(
                    "onDropHover",
                    vec![
                        EmitParam {
                            name: "key".into(),
                            r#type: EmitPayloadType::Text,
                        },
                        EmitParam {
                            name: "kind".into(),
                            r#type: EmitPayloadType::Text,
                        },
                        EmitParam {
                            name: "target-key".into(),
                            r#type: EmitPayloadType::Text,
                        },
                        EmitParam {
                            name: "position".into(),
                            r#type: EmitPayloadType::Text,
                        },
                    ],
                ),
                emit(
                    "onDrop",
                    vec![
                        EmitParam {
                            name: "key".into(),
                            r#type: EmitPayloadType::Text,
                        },
                        EmitParam {
                            name: "kind".into(),
                            r#type: EmitPayloadType::Text,
                        },
                        EmitParam {
                            name: "target-key".into(),
                            r#type: EmitPayloadType::Text,
                        },
                        EmitParam {
                            name: "position".into(),
                            r#type: EmitPayloadType::Text,
                        },
                    ],
                ),
            ],
        );
        let draggable = node_with(
            "HostDraggable",
            vec![
                LayoutProp {
                    name: "drag-key".into(),
                    value: LayoutPropValue::SlotRef("drag-key".into()),
                },
                LayoutProp {
                    name: "drag-kind".into(),
                    value: LayoutPropValue::SlotRef("drag-kind".into()),
                },
                LayoutProp {
                    name: "drag-label".into(),
                    value: LayoutPropValue::SlotRef("drag-label".into()),
                },
                LayoutProp {
                    name: "drag-disabled".into(),
                    value: LayoutPropValue::SlotRef("drag-disabled".into()),
                },
                LayoutProp {
                    name: "onDragStart".into(),
                    value: LayoutPropValue::EmitRef("onDragStart".into()),
                },
                LayoutProp {
                    name: "onDragEnd".into(),
                    value: LayoutPropValue::EmitRef("onDragEnd".into()),
                },
            ],
            vec![node_with(
                "Text",
                vec![LayoutProp {
                    name: "content".into(),
                    value: LayoutPropValue::String("Card".into()),
                }],
                vec![],
            )],
        );
        let drop_target = node_with(
            "HostDropTarget",
            vec![
                LayoutProp {
                    name: "drop-key".into(),
                    value: LayoutPropValue::String("lane-a".into()),
                },
                LayoutProp {
                    name: "accepts".into(),
                    value: LayoutPropValue::SlotRef("accepted-kinds".into()),
                },
                LayoutProp {
                    name: "drop-disabled".into(),
                    value: LayoutPropValue::SlotRef("drop-disabled".into()),
                },
                LayoutProp {
                    name: "onDragEnter".into(),
                    value: LayoutPropValue::EmitRef("onDragEnter".into()),
                },
                LayoutProp {
                    name: "onDragLeave".into(),
                    value: LayoutPropValue::EmitRef("onDragLeave".into()),
                },
                LayoutProp {
                    name: "onDropHover".into(),
                    value: LayoutPropValue::EmitRef("onDropHover".into()),
                },
                LayoutProp {
                    name: "onDrop".into(),
                    value: LayoutPropValue::EmitRef("onDrop".into()),
                },
            ],
            vec![draggable],
        );
        let out = from_pipeline(&m, &layout("Board", drop_target), &empty_style("Board"))
            .expect("emit native Flutter drag/drop")
            .output;

        for expected in [
            "import 'package:flutter/services.dart';",
            "import 'package:flutter/semantics.dart';",
            "class _MosaicDragScope extends StatefulWidget",
            "final List<_MosaicDropTargetState> _targets",
            "Draggable<_MosaicDragData>(",
            "DragTarget<_MosaicDragData>(",
            "LogicalKeyboardKey.space",
            "LogicalKeyboardKey.enter",
            "LogicalKeyboardKey.escape",
            "LogicalKeyboardKey.arrowDown",
            "SemanticsService.announce",
            "onTap: disabled && scope._active == null ? null : () => _toggle(context)",
            "previous?.leave(data);",
            "next.enter(data);",
            "next.hover(data, 'into');",
            "_MosaicDragScope(",
            "acceptsKinds: acceptedKinds",
            "disabled: _mosaicTruthy(dragDisabled)",
            "disabled: _mosaicTruthy(dropDisabled)",
            "BoardEventDragStart(key: dragKey.toString(), kind: dragKind.toString())",
            "BoardEventDragEnd(key: dragKey.toString(), kind: dragKind.toString(), dropped: dropped)",
            "BoardEventDragEnter(key: data.key, kind: data.kind)",
            "BoardEventDragLeave(key: data.key, kind: data.kind)",
            "BoardEventDropHover(key: data.key, kind: data.kind, targetKey: \"lane-a\", position: position)",
            "BoardEventDrop(key: data.key, kind: data.kind, targetKey: \"lane-a\", position: position)",
        ] {
            assert!(out.contains(expected), "missing `{expected}`:\n{out}");
        }
    }

    #[test]
    fn styled_draggable_gap_wraps_the_evaluated_vertical_child_list() {
        let m = component("Card", vec![slot("visible", SlotType::Bool, true)], vec![]);
        let mut draggable = node_with(
            "HostDraggable",
            vec![],
            vec![
                text_node("always"),
                if_node(
                    LayoutPropValue::SlotRef("visible".into()),
                    vec![text_node("sometimes")],
                ),
            ],
        );
        draggable.part_name = Some("card".into());
        let l = layout("Card", draggable);
        let s = style_with_part(
            "Card",
            "card",
            vec![
                StyleProp {
                    name: "background".into(),
                    value: "#ffffff".into(),
                },
                StyleProp {
                    name: "gap".into(),
                    value: "6px".into(),
                },
            ],
        );

        let out = from_pipeline(&m, &l, &s)
            .expect("emit draggable gap")
            .output;
        let list_start = out
            .find("Column(children: _mosaicWithGap(<Widget>[")
            .expect("draggable body must use the gap helper");
        let conditional = out
            .find("_mosaicTruthy(visible)")
            .expect("conditional child must stay in the evaluated list");
        let call_end = out
            .find("], 6, Axis.vertical))")
            .expect("vertical gap helper call must close after the list");
        assert!(
            list_start < conditional && conditional < call_end,
            "got:\n{out}"
        );
        assert!(dropped_style_properties(&m, &l, &s).is_empty());
    }

    #[test]
    fn plain_drop_target_first_if_else_defines_the_gap_helper_it_calls() {
        let m = component("Lane", vec![slot("visible", SlotType::Bool, true)], vec![]);
        let mut target = node_with(
            "HostDropTarget",
            vec![],
            vec![
                if_node(
                    LayoutPropValue::SlotRef("visible".into()),
                    vec![text_node("yes")],
                ),
                else_node(vec![text_node("no")]),
            ],
        );
        target.part_name = Some("lane".into());
        let l = layout("Lane", target);
        let s = style_with_part(
            "Lane",
            "lane",
            vec![StyleProp {
                name: "gap".into(),
                value: "9".into(),
            }],
        );

        let out = from_pipeline(&m, &l, &s)
            .expect("emit conditional drop-target gap")
            .output;
        let call = out
            .find("Column(children: _mosaicWithGap(<Widget>[")
            .expect("the evaluated conditional list must call the gap helper");
        let condition = out[call..]
            .find("_mosaicTruthy(visible)")
            .expect("the If/Else pair must remain inside the evaluated list");
        let call_end = out[call..]
            .find("], 9, Axis.vertical))")
            .expect("the vertical gap call must close after the conditional");
        assert!(condition < call_end, "got:\n{out}");
        assert_eq!(out.matches("List<Widget> _mosaicWithGap(").count(), 1);
        assert!(out.contains("DragTarget<_MosaicDragData>("), "got:\n{out}");
        assert!(dropped_style_properties(&m, &l, &s).is_empty());
    }

    #[test]
    fn decorated_draggable_first_if_else_keeps_a_following_child_in_the_gap_list() {
        let m = component("Card", vec![slot("visible", SlotType::Bool, true)], vec![]);
        let mut draggable = node_with(
            "HostDraggable",
            vec![],
            vec![
                if_node(
                    LayoutPropValue::SlotRef("visible".into()),
                    vec![text_node("yes")],
                ),
                else_node(vec![text_node("no")]),
                text_node("after"),
            ],
        );
        draggable.part_name = Some("card".into());
        let l = layout("Card", draggable);
        let s = style_with_part(
            "Card",
            "card",
            vec![
                StyleProp {
                    name: "background".into(),
                    value: "#ffffff".into(),
                },
                StyleProp {
                    name: "gap".into(),
                    value: "6px".into(),
                },
            ],
        );

        let out = from_pipeline(&m, &l, &s)
            .expect("emit decorated conditional draggable gap")
            .output;
        let call = out
            .find("Column(children: _mosaicWithGap(<Widget>[")
            .expect("the multi-child decorated body must call the gap helper");
        let condition = out[call..]
            .find("_mosaicTruthy(visible)")
            .expect("the If/Else pair must remain inside the evaluated list");
        let following = out[call..]
            .find("\"after\"")
            .expect("the ordinary child after the If/Else pair must survive lowering");
        let call_end = out[call..]
            .find("], 6, Axis.vertical))")
            .expect("the vertical gap call must close after every child");
        assert!(condition < following && following < call_end, "got:\n{out}");
        assert_eq!(out.matches("List<Widget> _mosaicWithGap(").count(), 1);
        assert!(out.contains("Draggable<_MosaicDragData>("), "got:\n{out}");
        assert!(dropped_style_properties(&m, &l, &s).is_empty());
    }

    #[test]
    fn drop_target_gap_spaces_a_single_for_body_after_evaluation() {
        let m = component(
            "Lane",
            vec![slot(
                "items",
                SlotType::List(Box::new(ListInnerType::Text)),
                true,
            )],
            vec![],
        );
        let mut target = node_with(
            "HostDropTarget",
            vec![],
            vec![for_node(
                LayoutPropValue::SlotRef("items".into()),
                "item",
                Some("index"),
                vec![text_node("item")],
            )],
        );
        target.part_name = Some("lane".into());
        let l = layout("Lane", target);
        let s = style_with_part(
            "Lane",
            "lane",
            vec![StyleProp {
                name: "gap".into(),
                value: "9".into(),
            }],
        );

        let out = from_pipeline(&m, &l, &s)
            .expect("emit drop-target gap")
            .output;
        assert!(
            out.contains("child: Column(children: _mosaicWithGap(<Widget>[\n")
                && out.contains("...items.map((item)")
                && out.contains("], 9, Axis.vertical))"),
            "got:\n{out}"
        );
        assert!(dropped_style_properties(&m, &l, &s).is_empty());
    }

    #[test]
    fn non_drag_component_omits_drag_runtime_and_services_import() {
        let out = from_pipeline(
            &component("Plain", vec![], vec![]),
            &layout("Plain", node("Box")),
            &empty_style("Plain"),
        )
        .expect("emit non-drag component")
        .output;
        assert!(!out.contains("package:flutter/services.dart"));
        assert!(!out.contains("_MosaicDragScope"));
        assert!(!out.contains("Draggable<_MosaicDragData>"));
    }

    #[test]
    fn empty_drop_target_preserves_authored_minimum_hit_area() {
        let style = StyleDef {
            component_name: "Board".into(),
            parts: vec![PartStyle {
                name: "lane".into(),
                base: vec![StyleProp {
                    name: "min-height".into(),
                    value: "60".into(),
                }],
                transitions: vec![],
                states: vec![],
            }],
        };
        let mut target = node_with(
            "HostDropTarget",
            vec![LayoutProp {
                name: "drop-key".into(),
                value: LayoutPropValue::String("empty-lane".into()),
            }],
            vec![],
        );
        target.part_name = Some("lane".into());
        let out = from_pipeline(
            &component("Board", vec![], vec![]),
            &layout("Board", target),
            &style,
        )
        .expect("emit styled empty drop target")
        .output;
        assert!(out.contains("constraints: const BoxConstraints(minHeight: 60)"));
    }

    /// SECURITY — a non-numeric opacity must not become Dart code.
    ///
    /// Same class as the colour hole below, on a different helper: the
    /// fallback arm interpolated authored text straight into
    /// `Opacity(opacity: {expr}, ..)`.
    #[test]
    fn a_non_numeric_opacity_is_refused() {
        for hostile in ["1 ), child: evil(/*", "0.5)+f(", "inf", "NaN", "abc"] {
            let out = dart_opacity_literal(hostile);
            assert_eq!(out, "1.0", "`{hostile}` must not reach generated Dart");
        }
        // The legitimate side, so a fix that always returned "1.0" fails.
        assert_eq!(dart_opacity_literal("0.5"), dart_double_literal(0.5));
        assert_eq!(dart_opacity_literal(" 1 "), dart_double_literal(1.0));
    }

    /// SECURITY — a colour is validated by its DIGITS, not its length.
    ///
    /// `css_color_to_dart` checked only that 6 or 8 characters followed
    /// the `#`, then interpolated them into a Dart expression. Quoted
    /// stylesheet values reach it verbatim, so `"#00)+E(/*"` escaped the
    /// `Color(..)` argument and opened a comment that swallowed the next
    /// widget property — code injection into generated Dart.
    ///
    /// Both directions: the hostile forms are refused and the legitimate
    /// ones still parse, so a fix that simply returned `None` always
    /// would fail here.
    #[test]
    fn a_colour_that_is_not_hex_is_refused() {
        for hostile in [
            "#00)+E(/*",
            "#*/0000",
            "#AA)AAA",
            "#",
            "#00000000)+",
            "#zzzzzz",
        ] {
            assert_eq!(
                css_color_to_dart(hostile),
                None,
                "`{hostile}` must not reach generated Dart"
            );
        }
        assert_eq!(
            css_color_to_dart("#243146"),
            Some("const Color(0xFF243146)".to_string())
        );
        assert_eq!(
            css_color_to_dart("#80243146"),
            Some("const Color(0x80243146)".to_string())
        );
        assert_eq!(css_color_to_dart("#abcdef"), css_color_to_dart("#ABCDEF"));
    }

    /// A non-finite width must not become a bare Dart identifier.
    #[test]
    fn a_non_finite_width_falls_back_to_zero() {
        for bad in ["inf", "-inf", "NaN", "1e400", "infinity"] {
            assert_eq!(parse_pixel_value(bad), "0", "`{bad}` must not survive");
        }
        assert_eq!(parse_pixel_value("4px"), "4");
        assert_eq!(parse_pixel_value("1.5"), "1.5");
    }

    // ----- UI79: per-edge borders ---------------------------------------

    /// Each authored edge becomes its own `BorderSide`, and a part that
    /// authors none keeps the byte-identical `Border.all` it emits today.
    ///
    /// The `Border.all` half is the one with teeth: switching every
    /// bordered part to the per-side form would look like a success here
    /// while changing output for every part in every product.
    #[test]
    fn ui79_per_edge_borders_become_border_sides() {
        let m = |pairs: &[(&str, &str)]| {
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect::<HashMap<String, String>>()
        };

        let solid = m(&[
            ("border-bottom-width", "1px"),
            ("border-bottom-style", "solid"),
        ]);
        assert!(lowered_solid_per_edge_style(
            &solid,
            "bottom",
            solid.get("border-bottom-width")
        ));
        let dashed = m(&[
            ("border-bottom-width", "1px"),
            ("border-bottom-style", "dashed"),
        ]);
        assert!(!lowered_solid_per_edge_style(
            &dashed,
            "bottom",
            dashed.get("border-bottom-width")
        ));
        let zero = m(&[
            ("border-bottom-width", "0px"),
            ("border-bottom-style", "solid"),
        ]);
        assert!(!lowered_solid_per_edge_style(
            &zero,
            "bottom",
            zero.get("border-bottom-width")
        ));

        // No edge authored -> None, which is what leaves `Border.all` in
        // place at the call site.
        assert_eq!(
            per_edge_border_expr(&m(&[("border-width", "1px"), ("border-color", "#112233")])),
            None,
            "the shorthand alone must not switch to the per-side form"
        );
        assert_eq!(per_edge_border_expr(&m(&[("padding", "8px")])), None);

        // One edge -> exactly one side.
        let one = per_edge_border_expr(&m(&[
            ("border-bottom-width", "4px"),
            ("border-bottom-color", "#243146"),
        ]))
        .expect("bottom edge");
        assert!(
            one.contains("bottom: BorderSide(color: const Color(0xFF243146), width: 4)"),
            "got: {one}"
        );
        for other in ["top:", "right:", "left:"] {
            assert!(
                !one.contains(other),
                "one authored edge must not emit {other} — got: {one}"
            );
        }

        // Four edges -> four sides, each carrying its own colour.
        let all = per_edge_border_expr(&m(&[
            ("border-top-width", "2px"),
            ("border-top-color", "#110022"),
            ("border-right-width", "3px"),
            ("border-right-color", "#003311"),
            ("border-bottom-width", "4px"),
            ("border-bottom-color", "#243146"),
            ("border-left-width", "5px"),
            ("border-left-color", "#445566"),
        ]))
        .expect("four edges");
        assert_eq!(all.matches("BorderSide(").count(), 4, "got: {all}");
        assert!(
            all.contains("width: 2") && all.contains("width: 5"),
            "got: {all}"
        );

        // An unauthored half falls back to the shorthand — the CSS
        // cascade answer (UI79 §3 rule 3).
        let mixed = per_edge_border_expr(&m(&[
            ("border-color", "#ABCDEF"),
            ("border-bottom-width", "2px"),
        ]))
        .expect("bottom edge with inherited colour");
        assert!(
            mixed.contains("bottom: BorderSide(color: const Color(0xFFABCDEF), width: 2)"),
            "got: {mixed}"
        );
        assert_eq!(mixed.matches("BorderSide(").count(), 1, "got: {mixed}");

        // A negative width would type-check and then trip `BorderSide`'s
        // runtime assert, so the edge is skipped rather than emitted.
        assert_eq!(
            per_edge_border_expr(&m(&[("border-bottom-width", "-1px")])),
            None,
            "a negative width must not reach BorderSide"
        );
    }

    // ----- HostNavigationSplit ------------------------------------------

    /// #15851: every `collapse: auto` split emits its children twice, so the
    /// emitter bounds how deeply they nest instead of emitting 2^depth copies.
    #[test]
    fn nested_auto_splits_are_bounded_and_never_splits_are_not() {
        fn nested(depth: u32, collapse: &str) -> LayoutNode {
            let leaf = node_with(
                "Text",
                vec![LayoutProp {
                    name: "content".into(),
                    value: LayoutPropValue::String("Leaf".into()),
                }],
                vec![],
            );
            let mut node = leaf.clone();
            for _ in 0..depth {
                node = node_with(
                    "HostNavigationSplit",
                    vec![
                        LayoutProp {
                            name: "pane-title".into(),
                            value: LayoutPropValue::String("Pane".into()),
                        },
                        LayoutProp {
                            name: "collapse".into(),
                            value: LayoutPropValue::Keyword(collapse.into()),
                        },
                    ],
                    vec![node, leaf.clone()],
                );
            }
            node
        }
        let m = component("Shell", vec![], vec![]);
        let emit = |root| from_pipeline(&m, &layout("Shell", root), &empty_style("Shell"));

        let ok = emit(nested(MAX_DUPLICATING_SPLIT_DEPTH, "auto")).expect("at the limit");
        assert!(ok.output.contains("Drawer("));
        let Err(err) = emit(nested(MAX_DUPLICATING_SPLIT_DEPTH + 1, "auto")) else {
            panic!("past the limit must be refused");
        };
        assert!(
            format!("{err:?}").contains("nested `collapse: auto`"),
            "{err:?}"
        );

        // `never` emits each child once, so depth costs nothing extra.
        emit(nested(30, "never")).expect("never-splits do not duplicate");
    }

    #[test]
    fn host_navigation_split_auto_uses_regular_row_and_compact_drawer() {
        let m = component("Shell", vec![], vec![]);
        let l = layout(
            "Shell",
            node_with(
                "HostNavigationSplit",
                vec![
                    LayoutProp {
                        name: "pane-title".into(),
                        value: LayoutPropValue::String("Projects".into()),
                    },
                    LayoutProp {
                        name: "pane-width".into(),
                        value: LayoutPropValue::Number(236.0),
                    },
                ],
                vec![
                    node_with(
                        "Text",
                        vec![LayoutProp {
                            name: "content".into(),
                            value: LayoutPropValue::String("Pane".into()),
                        }],
                        vec![],
                    ),
                    node_with(
                        "Text",
                        vec![LayoutProp {
                            name: "content".into(),
                            value: LayoutPropValue::String("Detail".into()),
                        }],
                        vec![],
                    ),
                ],
            ),
        );

        let out = from_pipeline(&m, &l, &empty_style("Shell"))
            .expect("navigation split")
            .output;
        assert!(out.contains("LayoutBuilder("), "{out}");
        assert!(out.contains("constraints.maxWidth < 600"), "{out}");
        assert!(out.contains("drawer: Drawer("), "{out}");
        assert!(out.contains("label: \"Projects\""), "{out}");
        assert!(out.contains("width: 236"), "{out}");
        assert!(out.contains("return Row("), "{out}");
        assert!(out.contains("Expanded("), "{out}");

        // #15834 -- a drawer nothing can open is not a navigation pane.
        //
        // Flutter draws the hamburger only from an `AppBar`, and this
        // Scaffold has none, so before this the pane opened on an edge-drag
        // gesture and nothing else: measured on the generated fixture at
        // 500px, 0 buttons and ZERO actionable semantics nodes. The widget
        // test in `fixtures/host-navigation-split-test` is what proves the
        // pane actually opens when tapped; these are the cheap guards that
        // fail in seconds without a Flutter toolchain.
        assert!(
            out.contains("IconButton("),
            "the compact pane needs a control a user can press:\n{out}"
        );
        assert!(
            out.contains("Scaffold.of(context).openDrawer()"),
            "the control must open the pane:\n{out}"
        );
        assert!(
            out.contains("Builder("),
            "openDrawer needs a context below the Scaffold:\n{out}"
        );
        // Named, and named twice: Flutter's own drawer button reports both a
        // semantics label and a tooltip, and a `tooltip` alone leaves the
        // label empty.
        assert!(
            out.contains("semanticLabel: \"Projects\""),
            "the control must be named for a screen reader:\n{out}"
        );
        assert!(
            out.contains("tooltip: \"Projects\""),
            "the control must carry a tooltip too:\n{out}"
        );
    }

    #[test]
    fn host_navigation_split_never_is_a_static_row() {
        let m = component("Shell", vec![], vec![]);
        let l = layout(
            "Shell",
            node_with(
                "HostNavigationSplit",
                vec![
                    LayoutProp {
                        name: "pane-title".into(),
                        value: LayoutPropValue::String("Workbench".into()),
                    },
                    LayoutProp {
                        name: "collapse".into(),
                        value: LayoutPropValue::Keyword("never".into()),
                    },
                ],
                vec![node("Column"), node("Column")],
            ),
        );

        let out = from_pipeline(&m, &l, &empty_style("Shell"))
            .expect("pinned navigation split")
            .output;
        assert!(out.contains("Row("), "{out}");
        assert!(!out.contains("LayoutBuilder("), "{out}");
        assert!(!out.contains("Drawer("), "{out}");
    }

    #[test]
    fn host_navigation_split_accepts_a_bound_pane_title() {
        let m = component(
            "Shell",
            vec![slot("nav-title", SlotType::Text, true)],
            vec![],
        );
        let l = layout(
            "Shell",
            node_with(
                "HostNavigationSplit",
                vec![LayoutProp {
                    name: "pane-title".into(),
                    value: LayoutPropValue::SlotRef("nav-title".into()),
                }],
                vec![node("Column"), node("Column")],
            ),
        );

        let out = from_pipeline(&m, &l, &empty_style("Shell"))
            .expect("bound navigation split title")
            .output;
        assert!(out.contains("label: navTitle"), "{out}");
    }

    #[test]
    fn host_navigation_split_rejects_a_non_pair_defensively() {
        let m = component("Shell", vec![], vec![]);
        let l = layout(
            "Shell",
            node_with(
                "HostNavigationSplit",
                vec![LayoutProp {
                    name: "pane-title".into(),
                    value: LayoutPropValue::String("Projects".into()),
                }],
                vec![node("Column")],
            ),
        );

        let error = from_pipeline(&m, &l, &empty_style("Shell"))
            .expect_err("one child must not lower")
            .to_string();
        assert!(error.contains("takes exactly two children"), "{error}");
    }

    // ----- HostScroll ---------------------------------------------------

    /// UI61 — the axis reaches the Dart. `both` is asserted as real
    /// NESTING rather than as a `scrollDirection` string, because
    /// Flutter has no two-axis scroll view: an emitter that merely wrote
    /// `scrollDirection: Axis.horizontal` for `both` would scroll
    /// sideways only, and would pass any assertion that just looked for
    /// the word "horizontal".
    #[test]
    fn ui61_each_axis_selects_its_scroll_view_shape() {
        let render = |axis: Option<&str>| {
            let props = axis
                .map(|a| {
                    vec![LayoutProp {
                        name: "axis".into(),
                        value: LayoutPropValue::Keyword(a.into()),
                    }]
                })
                .unwrap_or_default();
            let root = node_with(
                "HostScroll",
                props,
                vec![node_with(
                    "Text",
                    vec![LayoutProp {
                        name: "content".into(),
                        value: LayoutPropValue::String("row".into()),
                    }],
                    vec![],
                )],
            );
            from_pipeline(
                &component("X", vec![], vec![]),
                &layout("X", root),
                &empty_style("X"),
            )
            .expect("emit scroll")
            .output
        };

        // The default names no axis at all — Flutter's own default is
        // vertical, and this is what keeps existing output still.
        let vertical = render(None);
        assert_eq!(
            vertical,
            render(Some("vertical")),
            "an explicit `axis: vertical` must emit exactly the default"
        );
        assert!(
            !vertical.contains("scrollDirection"),
            "the vertical default must not name a direction, got:\n{vertical}"
        );

        let horizontal = render(Some("horizontal"));
        assert_eq!(
            horizontal.matches("SingleChildScrollView").count(),
            1,
            "horizontal is ONE scroll view, got:\n{horizontal}"
        );
        assert!(
            horizontal.contains("scrollDirection: Axis.horizontal"),
            "got:\n{horizontal}"
        );

        let both = render(Some("both"));
        assert_eq!(
            both.matches("SingleChildScrollView").count(),
            2,
            "`both` must nest a horizontal view inside a vertical one, got:\n{both}"
        );
        assert_eq!(
            both.matches("scrollDirection: Axis.horizontal").count(),
            1,
            "only the INNER view names an axis, got:\n{both}"
        );
    }

    #[test]
    fn host_scroll_with_one_child_wraps_in_single_child_scroll_view() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "HostScroll",
                vec![],
                vec![node_with(
                    "Text",
                    vec![LayoutProp {
                        name: "content".into(),
                        value: LayoutPropValue::String("Long content".into()),
                    }],
                    vec![],
                )],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(r.output.contains("SingleChildScrollView"));
        // Whitespace-tolerant: the recursed Text emitter inserts its
        // own indent before the `Text(...)` token. Assert the
        // `child:` keyword and the Text expression appear in order,
        // not that they're separated by exactly one space.
        let body_pos = r.output.find("child:").expect("child: keyword present");
        let text_pos = r.output[body_pos..]
            .find("Text(\"Long content\")")
            .expect("Text expression present after child:");
        assert!(
            text_pos < 200,
            "Text expression should be close to `child:` keyword; output:\n{}",
            r.output
        );
    }

    #[test]
    fn host_scroll_fixed_height_bounds_its_native_viewport() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            flex_node_with_part(
                "HostScroll",
                "source-preview",
                vec![node_with(
                    "Text",
                    vec![LayoutProp {
                        name: "content".into(),
                        value: LayoutPropValue::String("Long source".into()),
                    }],
                    vec![],
                )],
            ),
        );
        let style = style_with_part(
            "X",
            "source-preview",
            vec![StyleProp {
                name: "height".into(),
                value: "180".into(),
            }],
        );

        let result = from_pipeline(&m, &l, &style).expect("emit bounded scroll viewport");
        assert!(
            result.output.contains("SizedBox(")
                && result.output.contains("height: 180")
                && result.output.contains("SingleChildScrollView("),
            "got:\n{}",
            result.output
        );
        assert!(
            dropped_style_properties(&m, &l, &style)
                .iter()
                .all(|property| property.name != "height"),
            "HostScroll height must not be reported as dropped"
        );
    }

    #[test]
    fn bounded_column_honors_flex_grow_on_host_surface() {
        let m = component("X", vec![slot("surface", SlotType::Node, true)], vec![]);
        let l = layout(
            "X",
            node_with(
                "Column",
                vec![],
                vec![LayoutNode {
                    tag: "HostSurface".into(),
                    part_name: Some("surface".into()),
                    props: vec![LayoutProp {
                        name: "content".into(),
                        value: LayoutPropValue::SlotRef("surface".into()),
                    }],
                    children: vec![],
                }],
            ),
        );
        let style = style_with_part(
            "X",
            "surface",
            vec![StyleProp {
                name: "flex-grow".into(),
                value: "1".into(),
            }],
        );

        let result = from_pipeline(&m, &l, &style).expect("emit flexible surface");
        assert!(
            result.output.contains("Expanded(flex: 1, child:")
                && result.output.contains("surface)"),
            "got:\n{}",
            result.output
        );
        assert!(
            dropped_style_properties(&m, &l, &style)
                .iter()
                .all(|property| property.name != "flex-grow"),
            "bounded Column flex-grow must not be reported as dropped"
        );
    }

    // ----- Component-name mismatch error path ---------------------------

    #[test]
    fn component_name_mismatch_returns_error() {
        let m = component("Alpha", vec![], vec![]);
        let l = layout("Beta", node("Box"));
        let err = from_pipeline(&m, &l, &empty_style("Alpha")).unwrap_err();
        assert!(matches!(
            err,
            PipelineEmitError::ComponentNameMismatch { .. }
        ));
    }

    // ----- Dart-string escape safety ------------------------------------

    #[test]
    fn text_with_special_chars_in_string_is_escaped() {
        // Dart interpolates `$ident` inside double-quoted strings, so
        // a `$` in user content must be escaped. Same for `"` and `\`.
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "Text",
                vec![LayoutProp {
                    name: "content".into(),
                    value: LayoutPropValue::String("Hello $world \" \\".into()),
                }],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        // `$` becomes `\$`; `"` becomes `\"`; `\` becomes `\\`.
        assert!(
            r.output.contains(r#"Text("Hello \$world \" \\")"#),
            "expected escaped string, got:\n{}",
            r.output
        );
    }

    // ----- Reserved-keyword slot rejection -----------------------------

    #[test]
    fn slot_name_clashing_with_dart_keyword_is_rejected() {
        let m = component("X", vec![slot("class", SlotType::Text, true)], vec![]);
        let l = layout("X", node("Box"));
        let err = from_pipeline(&m, &l, &empty_style("X")).unwrap_err();
        assert!(matches!(err, PipelineEmitError::UnsafeSlotName(_)));
    }

    // ----- Style → Container args --------------------------------------

    /// Security regression: the unresolved-component-reference
    /// fallback writes the tag into a `/* ... */` block comment.
    /// A malicious tag like `Foo*/dispatch(evil());/*` would
    /// terminate the comment early and inject arbitrary Dart code.
    /// The validator rejects anything that isn't a clean
    /// PascalCase identifier before splicing.
    #[test]
    fn component_reference_with_comment_terminator_is_rejected() {
        let m = component("Host", vec![], vec![]);
        let l = layout("Host", node("Foo*/dispatch(evil());/*"));
        let err = from_pipeline(&m, &l, &empty_style("Host")).unwrap_err();
        assert!(
            matches!(err, PipelineEmitError::UnknownPrimitive(_)),
            "expected UnknownPrimitive rejection for tag with `*/`, got {err:?}"
        );
    }

    #[test]
    fn input_is_a_primitive_not_an_unresolved_component_reference() {
        // #14861. `Input` is the pre-UI29 spelling of `HostInput`, and every
        // other emitter of the eight accepts both. Flutter accepted only
        // `HostInput`, so a bare `Input` fell through to the
        // unresolved-component fallback and became `SizedBox.shrink()` -- an
        // empty widget where a text field belongs, with NO degradation
        // reported.
        //
        // It reached a shipped product: `mosaic-pkg-notes` authors
        // `Input [ notes-body-input ]`, TaskApp embeds Notes, and TaskApp's
        // Flutter build had no notes input while reporting zero degradations.
        let m = component("Host", vec![slot("v", SlotType::Text, true)], vec![]);
        let l = layout(
            "Host",
            node_with(
                "Input",
                vec![LayoutProp {
                    name: "value".into(),
                    value: LayoutPropValue::SlotRef("v".into()),
                }],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Host"))
            .expect("ok")
            .output;
        assert!(
            !out.contains("not yet resolved"),
            "Input must not take the unresolved-component path, got:\n{out}"
        );
        assert!(out.contains("TextField"), "got:\n{out}");
    }

    /// #15930 — the kernel `HostInput` grows into a text area too, and with
    /// `TextInputAction.newline` an `onSubmitted` handler could never fire,
    /// so a multiline field emits none: Enter is a line break, as everywhere.
    #[test]
    fn multiline_host_input_is_a_text_area_without_a_dead_submit_handler() {
        let m = component(
            "Host",
            vec![slot("v", SlotType::Text, true)],
            vec![EmitDecl { name: "onSave".into(), params: vec![] }],
        );
        let make = |multiline: &str| {
            let props = vec![
                LayoutProp { name: "value".into(), value: LayoutPropValue::SlotRef("v".into()) },
                LayoutProp { name: "multiline".into(), value: LayoutPropValue::Keyword(multiline.into()) },
                LayoutProp { name: "onCommit".into(), value: LayoutPropValue::EmitRef("onSave".into()) },
            ];
            from_pipeline(&m, &layout("Host", node_with("HostInput", props, vec![])), &empty_style("Host"))
                .expect("ok")
                .output
        };
        let multi = make("true");
        assert!(multi.contains("textInputAction: TextInputAction.newline,"), "{multi}");
        assert!(multi.contains("maxLines: null,"), "{multi}");
        assert!(!multi.contains("onSubmitted"), "{multi}");
        let single = make("false");
        assert!(single.contains("onSubmitted: (value) => dispatch(HostEventSave()),"), "{single}");
        assert!(!single.contains("CallbackShortcuts"), "{single}");
        assert!(!single.contains("_mosaicCommitChords"), "{single}");
    }

    /// UI25 §4 — a text area commits on Ctrl+Enter, or Cmd+Enter on macOS,
    /// from a hardware keyboard. `CallbackShortcuts` around the TextField
    /// sees the chord on its way up the focus tree, and a handled key event
    /// never reaches the text input, so the chord adds no newline. A
    /// text-payload commit carries the controller's current text, as the
    /// single-line `onSubmitted` carries its submitted value.
    #[test]
    fn multiline_host_input_commits_on_ctrl_or_cmd_enter() {
        let m = component(
            "Host",
            vec![slot("v", SlotType::Text, true)],
            vec![EmitDecl {
                name: "onSave".into(),
                params: vec![EmitParam {
                    name: "value".into(),
                    r#type: EmitPayloadType::Text,
                }],
            }],
        );
        for tag in ["HostInput", "Input"] {
            let props = vec![
                LayoutProp { name: "value".into(), value: LayoutPropValue::SlotRef("v".into()) },
                LayoutProp { name: "multiline".into(), value: LayoutPropValue::Keyword("true".into()) },
                LayoutProp { name: "onCommit".into(), value: LayoutPropValue::EmitRef("onSave".into()) },
            ];
            let out = from_pipeline(&m, &layout("Host", node_with(tag, props, vec![])), &empty_style("Host"))
                .expect("ok")
                .output;
            let lines: Vec<&str> = out.lines().map(str::trim).collect();
            assert!(
                lines.windows(4).any(|w| w
                    == [
                        "builder: (mosaicController) => CallbackShortcuts(",
                        "bindings: _mosaicCommitChords(() => dispatch(HostEventSave(value: mosaicController.text))),",
                        "child: TextField(",
                        "controller: mosaicController,",
                    ]),
                "{tag}: {out}"
            );
            assert!(!out.contains("onSubmitted"), "{tag}: {out}");
            for chord in [
                "SingleActivator(LogicalKeyboardKey.enter, control: true): commit,",
                "SingleActivator(LogicalKeyboardKey.enter, meta: true): commit,",
                "SingleActivator(LogicalKeyboardKey.numpadEnter, control: true): commit,",
                "SingleActivator(LogicalKeyboardKey.numpadEnter, meta: true): commit,",
            ] {
                assert_eq!(out.matches(chord).count(), 1, "{tag}: `{chord}` once in {out}");
            }
            assert_eq!(
                out.matches("import 'package:flutter/services.dart';").count(),
                1,
                "{tag}: {out}"
            );
        }
    }

    #[test]
    fn multiline_input_is_a_growing_text_area_not_a_single_line_field() {
        // J3b-pre (#14416): Flutter never read `multiline`, so Trestle's note
        // body rendered as one line here and as a text area everywhere else.
        let m = component("Host", vec![slot("v", SlotType::Text, true)], vec![]);
        let make = |multiline: Option<&str>| {
            let mut props = vec![LayoutProp {
                name: "value".into(),
                value: LayoutPropValue::SlotRef("v".into()),
            }];
            if let Some(k) = multiline {
                props.push(LayoutProp {
                    name: "multiline".into(),
                    value: LayoutPropValue::Keyword(k.into()),
                });
            }
            from_pipeline(
                &m,
                &layout("Host", node_with("Input", props, vec![])),
                &empty_style("Host"),
            )
            .expect("ok")
            .output
        };
        let multi = make(Some("true"));
        for arg in [
            "keyboardType: TextInputType.multiline,",
            "textInputAction: TextInputAction.newline,",
            "minLines: 8,",
            "maxLines: null,",
        ] {
            assert!(multi.contains(arg), "missing `{arg}` in:\n{multi}");
        }
        for single in [make(None), make(Some("false"))] {
            assert!(
                !single.contains("maxLines"),
                "single-line stays single-line:\n{single}"
            );
        }
    }

    /// A clean PascalCase component reference the resolver did not inline
    /// is an ERROR, like it is on the other seven backends.
    ///
    /// This test used to assert the opposite: that such a tag produced a
    /// labelled `SizedBox.shrink()` placeholder and returned Ok, because
    /// package resolution was still a follow-up. That follow-up landed
    /// (UI34's resolver inlines every `pkg::P::C` before emit), and the
    /// placeholder became a way to ship a hole -- Ok meant every gate
    /// downstream passed with the component simply absent (#14892).
    ///
    /// Retargeted rather than deleted: the rule it protects, that a
    /// non-kernel PascalCase tag is handled deliberately rather than
    /// falling through by accident, is unchanged.
    #[test]
    fn clean_pascal_case_component_reference_is_an_error_not_a_placeholder() {
        let m = component("Host", vec![], vec![]);
        let l = layout("Host", node("UserCard"));
        let err = from_pipeline(&m, &l, &empty_style("Host")).unwrap_err();
        assert!(
            matches!(err, PipelineEmitError::UnknownPrimitive(ref t) if t == "UserCard"),
            "got: {err:?}"
        );
    }

    /// The placeholder must not come back by another route: nothing in a
    /// successful emit may claim a reference is "not yet resolved".
    #[test]
    fn no_emit_path_produces_an_unresolved_component_placeholder() {
        let m = component("Host", vec![slot("v", SlotType::Text, true)], vec![]);
        let l = layout(
            "Host",
            node_with(
                "Column",
                vec![],
                vec![text_node("hello"), node_with("Row", vec![], vec![])],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Host"))
            .expect("ok")
            .output;
        assert!(
            !out.contains("not yet resolved"),
            "a placeholder leaked into a successful emit:\n{out}"
        );
    }

    // =====================================================================
    // UI29-4 — HostLink / HostTooltip / HostNumberInput (Flutter)
    // =====================================================================

    /// UI29-4 Flutter test 1 — bare `HostLink` with literal href +
    /// label lowers to an `InkWell` wrapping a `Text(label)`, with
    /// the href interpolated into the `launchUrl` TODO comment.
    #[test]
    fn host_link_with_literal_href_and_label_emits_inkwell_with_launchurl_todo() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "HostLink",
                vec![
                    LayoutProp {
                        name: "href".into(),
                        value: LayoutPropValue::String("https://anthropic.com".into()),
                    },
                    LayoutProp {
                        name: "label".into(),
                        value: LayoutPropValue::String("Anthropic".into()),
                    },
                ],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        let out = &r.output;
        assert!(out.contains("InkWell("), "expected InkWell, got:\n{out}");
        assert!(
            out.contains(
                "/* TODO: launchUrl(Uri.parse(\"https://anthropic.com\")) — target=same */"
            ),
            "expected launchUrl TODO with href, got:\n{out}"
        );
        assert!(
            out.contains("Text(\"Anthropic\")"),
            "expected `Text(\"Anthropic\")`, got:\n{out}"
        );
    }

    /// #13052: a literal `href` carrying an explicit disallowed URI
    /// scheme is rejected at compile time when `external` is not
    /// `false` -- the path a real `launchUrl` call will eventually
    /// use (currently still a TODO comment, checked preventatively).
    #[test]
    fn host_link_disallowed_scheme_href_is_rejected() {
        for hostile in [
            "javascript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "intent:#Intent;action=android.intent.action.VIEW;end",
            "file:///etc/passwd",
        ] {
            let m = component("X", vec![], vec![]);
            let l = layout(
                "X",
                node_with(
                    "HostLink",
                    vec![LayoutProp {
                        name: "href".into(),
                        value: LayoutPropValue::String(hostile.to_string()),
                    }],
                    vec![],
                ),
            );
            let err = from_pipeline(&m, &l, &empty_style("X")).unwrap_err();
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
            let m = component("X", vec![], vec![]);
            let l = layout(
                "X",
                node_with(
                    "HostLink",
                    vec![LayoutProp {
                        name: "href".into(),
                        value: LayoutPropValue::String(hostile.to_string()),
                    }],
                    vec![],
                ),
            );
            let err = from_pipeline(&m, &l, &empty_style("X")).unwrap_err();
            assert!(
                matches!(err, PipelineEmitError::UnsafeUriScheme(ref h) if h == hostile),
                "expected UnsafeUriScheme for whitespace-obscured {hostile:?}, got: {err:?}"
            );
        }
    }

    /// #13052: allowed schemes and relative references (no scheme at
    /// all -- the common in-app-routing shape) stay valid.
    #[test]
    fn host_link_allowed_or_relative_href_still_compiles() {
        for safe in [
            "http://example.com",
            "https://example.com",
            "HTTPS://example.com",
            "mailto:hello@example.com",
            "#",
            "/about",
        ] {
            let m = component("X", vec![], vec![]);
            let l = layout(
                "X",
                node_with(
                    "HostLink",
                    vec![LayoutProp {
                        name: "href".into(),
                        value: LayoutPropValue::String(safe.to_string()),
                    }],
                    vec![],
                ),
            );
            let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
            assert!(
                out.contains(&format!("Uri.parse(\"{safe}\")")),
                "expected {safe:?} to still compile, got:\n{out}"
            );
        }
    }

    /// #13052: a disallowed scheme with `external: false` stays valid
    /// -- that path never reaches the eventual `launchUrl` call (it's
    /// dispatch-only), matching the native-widget backends' scoping.
    #[test]
    fn host_link_disallowed_scheme_href_stays_valid_with_external_false() {
        let m = component("X", vec![], vec![emit("onNavigate", vec![])]);
        let l = layout(
            "X",
            node_with(
                "HostLink",
                vec![
                    LayoutProp {
                        name: "href".into(),
                        value: LayoutPropValue::String("javascript:alert(1)".into()),
                    },
                    LayoutProp {
                        name: "external".into(),
                        value: LayoutPropValue::Keyword("false".into()),
                    },
                    LayoutProp {
                        name: "onActivate".into(),
                        value: LayoutPropValue::EmitRef("onNavigate".into()),
                    },
                ],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X"));
        assert!(
            r.is_ok(),
            "expected a disallowed scheme with external:false to compile, got: {r:?}"
        );
    }

    /// UI29-4 Flutter test 2 — `HostLink` with `external: false`
    /// suppresses the `launchUrl` TODO (host handles in-app routing
    /// via the `onActivate` dispatch instead).
    #[test]
    fn host_link_external_false_suppresses_launchurl_todo() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "HostLink",
                vec![
                    LayoutProp {
                        name: "href".into(),
                        value: LayoutPropValue::String("/about".into()),
                    },
                    LayoutProp {
                        name: "external".into(),
                        value: LayoutPropValue::Keyword("false".into()),
                    },
                ],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        let out = &r.output;
        assert!(
            !out.contains("launchUrl"),
            "external: false must NOT emit launchUrl TODO; got:\n{out}"
        );
        assert!(
            out.contains("InkWell("),
            "still expected InkWell, got:\n{out}"
        );
    }

    /// UI29-4 Flutter test 3 — `HostLink` with onActivate emits a
    /// real dispatch call inside the onTap closure.  v0.1.0 of this
    /// emitter shipped a `/* TODO: ... */` placeholder; the
    /// flutter-emit-other-hosts cycle replaces it with the real
    /// `<Component>Event<Case>(href: ...)` call.
    #[test]
    fn host_link_with_on_activate_emits_real_dispatch() {
        let m = component(
            "X",
            vec![],
            vec![emit(
                "onLinkActivated",
                vec![EmitParam {
                    name: "href".into(),
                    r#type: EmitPayloadType::Text,
                }],
            )],
        );
        let l = layout(
            "X",
            node_with(
                "HostLink",
                vec![
                    LayoutProp {
                        name: "href".into(),
                        value: LayoutPropValue::String("https://example.org".into()),
                    },
                    LayoutProp {
                        name: "onActivate".into(),
                        value: LayoutPropValue::EmitRef("onLinkActivated".into()),
                    },
                ],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            r.output.contains("dispatch(XEventLinkActivated(href:"),
            "expected real dispatch call, got:\n{}",
            r.output
        );
        // And no leftover TODO at the dispatch site.
        assert!(
            !r.output.contains("/* TODO: dispatch LinkActivated"),
            "expected no TODO placeholder, got:\n{}",
            r.output
        );
    }

    #[test]
    fn host_link_inside_indexed_for_dispatches_declared_number_payload() {
        let m = component(
            "Nav",
            vec![slot(
                "items",
                SlotType::List(Box::new(ListInnerType::Text)),
                true,
            )],
            vec![emit(
                "onSelect",
                vec![EmitParam {
                    name: "index".into(),
                    r#type: EmitPayloadType::Number,
                }],
            )],
        );
        let link = node_with(
            "HostLink",
            vec![
                LayoutProp {
                    name: "href".into(),
                    value: LayoutPropValue::String("#".into()),
                },
                LayoutProp {
                    name: "label".into(),
                    value: LayoutPropValue::Keyword("item".into()),
                },
                LayoutProp {
                    name: "external".into(),
                    value: LayoutPropValue::Keyword("false".into()),
                },
                LayoutProp {
                    name: "onActivate".into(),
                    value: LayoutPropValue::EmitRef("onSelect".into()),
                },
            ],
            vec![],
        );
        let l = layout(
            "Nav",
            node_with(
                "Row",
                vec![],
                vec![for_node(
                    LayoutPropValue::SlotRef("items".into()),
                    "item",
                    Some("i"),
                    vec![link],
                )],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Nav"))
            .expect("emit indexed links")
            .output;
        assert!(out.contains("final i = entry.key;"));
        assert!(out.contains("child: Text(item)"));
        assert!(out.contains("dispatch(NavEventSelect(index: i));"));
    }

    /// UI29-4 Flutter test 4 — `HostLink` injection regression. A
    /// malicious href containing `*/` should NOT terminate the
    /// `/* ... */` block comment early; `escape_dart_string` does
    /// not strip `*/` (it's not a Dart escape concern), so this
    /// test confirms the literal is escaped as a string AND the
    /// comment delimiter survives intact. Critically: the `$`
    /// interpolation char must be escaped to `\$` so a slot like
    /// `$cmd` can't trigger Dart string interpolation.
    #[test]
    fn host_link_with_special_chars_in_href_is_escaped() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "HostLink",
                vec![LayoutProp {
                    name: "href".into(),
                    value: LayoutPropValue::String("https://e.com?q=$cmd\"oops".into()),
                }],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        // `$` becomes `\$`; `"` becomes `\"` — both verified.
        assert!(
            r.output.contains(r#"\$cmd\"oops"#),
            "expected escaped `\\$cmd\\\"oops`, got:\n{}",
            r.output
        );
    }

    /// UI29-4 Flutter test 4b — security regression: an `href` value
    /// containing a `*/` sequence must NOT terminate the surrounding
    /// `/* TODO: launchUrl(...) */` block comment in the generated
    /// Dart. Dart's comment tokenizer is greedy and ignores
    /// string-literal quotes, so without the `*/` → `*\\u002f` rewrite
    /// inside the comment, an `href = "x*/exit(0);/*"` would let the
    /// injected `exit(0)` run inside the onTap closure. The fix
    /// substitutes `\\u002f` (which decodes to `/` inside the string
    /// at runtime) so the URL is unchanged but the source-level
    /// comment terminator is broken.
    #[test]
    fn host_link_with_comment_terminator_in_href_is_neutralised() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "HostLink",
                vec![LayoutProp {
                    name: "href".into(),
                    value: LayoutPropValue::String("x*/exit(0);/*".into()),
                }],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        let out = &r.output;

        // The launchUrl TODO comment must terminate exactly once,
        // at its intended `*/`. Find the opening `/* TODO: launchUrl`
        // and scan forward — the first `*/` we see must come AFTER
        // the closing `"))`, not in the middle of the href.
        let open_pos = out
            .find("/* TODO: launchUrl(Uri.parse(")
            .expect("expected launchUrl TODO opener");
        let after_open = &out[open_pos..];
        let close_pos = after_open.find("*/").expect("expected comment closer");
        let comment_body = &after_open[..close_pos];
        // The comment body must contain the neutralised sequence,
        // never the raw `*/` that would close the comment early.
        assert!(
            comment_body.contains("*\\u002f"),
            "expected `*/` to be neutralised to `*\\u002f` inside the comment; got body:\n{comment_body}"
        );
        // Sanity: `exit(0)` must appear ONLY inside the comment body,
        // never as live Dart between the closer and the next token.
        assert!(comment_body.contains("exit(0)"));
        let after_close = &after_open[close_pos + 2..];
        assert!(
            !after_close.contains("exit(0)"),
            "injection: `exit(0)` appears OUTSIDE the comment in:\n{after_close}"
        );
    }

    /// UI29-4 Flutter test 5 — `HostTooltip` wraps its single child
    /// in `Tooltip(message:, child:)`.
    #[test]
    fn host_tooltip_with_text_and_child_emits_tooltip_widget() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "HostTooltip",
                vec![LayoutProp {
                    name: "text".into(),
                    value: LayoutPropValue::String("Click to save".into()),
                }],
                vec![node_with(
                    "HostButton",
                    vec![LayoutProp {
                        name: "label".into(),
                        value: LayoutPropValue::String("Save".into()),
                    }],
                    vec![],
                )],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        let out = &r.output;
        assert!(out.contains("Tooltip("), "expected Tooltip, got:\n{out}");
        assert!(
            out.contains("message: \"Click to save\""),
            "expected `message:` arg, got:\n{out}"
        );
        assert!(
            out.contains("ElevatedButton"),
            "expected child ElevatedButton, got:\n{out}"
        );
    }

    /// UI29-4 Flutter test 6 — `HostTooltip` with slot-ref text uses
    /// the bare identifier (no `"..."` quoting).
    #[test]
    fn host_tooltip_with_slot_text_uses_bare_identifier() {
        let m = component("X", vec![slot("hint", SlotType::Text, true)], vec![]);
        let l = layout(
            "X",
            node_with(
                "HostTooltip",
                vec![LayoutProp {
                    name: "text".into(),
                    value: LayoutPropValue::SlotRef("hint".into()),
                }],
                vec![node("Box")],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            r.output.contains("message: hint,"),
            "expected `message: hint,`, got:\n{}",
            r.output
        );
    }

    /// UI29-4 Flutter test 7 — `HostNumberInput` lowers to a
    /// `TextField` with `keyboardType: TextInputType.number` (the
    /// primary mobile-keypad win) and a `TextEditingController`
    /// initialised from the bound slot's `.toString()`.
    #[test]
    fn host_number_input_emits_textfield_with_number_keyboard() {
        let m = component("X", vec![slot("quantity", SlotType::Number, true)], vec![]);
        let l = layout(
            "X",
            node_with(
                "HostNumberInput",
                vec![LayoutProp {
                    name: "value".into(),
                    value: LayoutPropValue::SlotRef("quantity".into()),
                }],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        let out = &r.output;
        assert!(
            out.contains("TextField("),
            "expected TextField, got:\n{out}"
        );
        assert!(
            out.contains("keyboardType: TextInputType.number"),
            "expected `TextInputType.number`, got:\n{out}"
        );
        assert!(
            out.contains("TextEditingController(text: quantity.toString())"),
            "expected `.toString()` on the slot, got:\n{out}"
        );
    }

    /// UI29-4 Flutter test 8 — `HostNumberInput` with `min`/`max`/
    /// `step` numeric literals emits them in the range hint
    /// comment. These come from `LayoutPropValue::Number(f64)` so
    /// they're injection-safe by construction.
    #[test]
    fn host_number_input_with_min_max_step_emits_range_hint() {
        let m = component("X", vec![slot("n", SlotType::Number, true)], vec![]);
        let l = layout(
            "X",
            node_with(
                "HostNumberInput",
                vec![
                    LayoutProp {
                        name: "value".into(),
                        value: LayoutPropValue::SlotRef("n".into()),
                    },
                    LayoutProp {
                        name: "min".into(),
                        value: LayoutPropValue::Number(0.0),
                    },
                    LayoutProp {
                        name: "max".into(),
                        value: LayoutPropValue::Number(100.0),
                    },
                    LayoutProp {
                        name: "step".into(),
                        value: LayoutPropValue::Number(5.0),
                    },
                ],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        let out = &r.output;
        assert!(
            out.contains("min: 0"),
            "expected `min: 0` in range hint, got:\n{out}"
        );
        assert!(
            out.contains("max: 100"),
            "expected `max: 100` in range hint, got:\n{out}"
        );
        assert!(
            out.contains("step: 5"),
            "expected `step: 5` in range hint, got:\n{out}"
        );
    }

    /// UI29-4 Flutter test 9 — `HostNumberInput` with `onChange`
    /// wires `onSubmitted` (commit semantics — spec §3.3 explicitly
    /// rejects per-keystroke dispatch for numeric fields).
    #[test]
    fn host_number_input_with_on_change_wires_on_submitted() {
        let m = component(
            "X",
            vec![slot("n", SlotType::Number, true)],
            vec![emit(
                "onValueChange",
                vec![EmitParam {
                    name: "value".into(),
                    r#type: EmitPayloadType::Number,
                }],
            )],
        );
        let l = layout(
            "X",
            node_with(
                "HostNumberInput",
                vec![
                    LayoutProp {
                        name: "value".into(),
                        value: LayoutPropValue::SlotRef("n".into()),
                    },
                    LayoutProp {
                        name: "onChange".into(),
                        value: LayoutPropValue::EmitRef("onValueChange".into()),
                    },
                ],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        let out = &r.output;
        assert!(
            out.contains("onSubmitted: (v) {"),
            "expected `onSubmitted:` (commit semantics), got:\n{out}"
        );
        // After flutter-emit-other-hosts: the dispatch is real, not
        // a TODO.  The event subclass is `<Component>Event<Case>`
        // with the parsed `value` payload.
        assert!(
            out.contains("dispatch(XEventValueChange(value: double.tryParse(v) ?? 0))"),
            "expected real dispatch call, got:\n{out}"
        );
        assert!(
            !out.contains("/* TODO: dispatch ValueChange"),
            "expected no TODO placeholder, got:\n{out}"
        );
    }

    /// EM-14 — a bound `placeholder` is the number field's `hintText`, as
    /// on `HostInput`. This read string literals only, so
    /// mosaic-pkg-toolkit's `NumberInput` (`placeholder : slot:
    /// placeholder`) showed no hint on Flutter, with nothing reported. The
    /// literal form is unchanged.
    #[test]
    fn host_number_input_bound_placeholder_is_the_hint_text() {
        let m = component(
            "X",
            vec![
                slot("n", SlotType::Number, true),
                slot("amount-hint", SlotType::Text, false),
            ],
            vec![],
        );
        for (value, expected) in [
            (
                LayoutPropValue::SlotRef("amount-hint".into()),
                "hintText: amountHint",
            ),
            (LayoutPropValue::Keyword("hint".into()), "hintText: hint"),
            (
                LayoutPropValue::Expr("( hints[0] )".into()),
                "hintText: ( hints[0] )",
            ),
            (
                LayoutPropValue::String("Amount".into()),
                "hintText: \"Amount\"",
            ),
        ] {
            let l = layout(
                "X",
                node_with(
                    "HostNumberInput",
                    vec![
                        LayoutProp {
                            name: "value".into(),
                            value: LayoutPropValue::SlotRef("n".into()),
                        },
                        LayoutProp {
                            name: "placeholder".into(),
                            value,
                        },
                    ],
                    vec![],
                ),
            );
            let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
            assert!(out.contains(expected), "expected `{expected}` in:\n{out}");
        }
    }

    /// EM-14 — a slot name that is not a Dart identifier is refused loudly,
    /// never spliced into the decoration.
    #[test]
    fn host_number_input_placeholder_unsafe_slot_name_is_rejected() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "HostNumberInput",
                vec![LayoutProp {
                    name: "placeholder".into(),
                    value: LayoutPropValue::SlotRef("x), evil(".into()),
                }],
                vec![],
            ),
        );
        let err = from_pipeline(&m, &l, &empty_style("X")).unwrap_err();
        assert!(
            matches!(err, PipelineEmitError::UnsafeSlotName(_)),
            "got {err:?}"
        );
    }

    /// UI29-4 Flutter test 10 — `HostNumberInput` with `disabled:
    /// true` keyword sets `enabled: false`.
    #[test]
    fn host_number_input_disabled_true_emits_enabled_false() {
        let m = component("X", vec![slot("n", SlotType::Number, true)], vec![]);
        let l = layout(
            "X",
            node_with(
                "HostNumberInput",
                vec![
                    LayoutProp {
                        name: "value".into(),
                        value: LayoutPropValue::SlotRef("n".into()),
                    },
                    LayoutProp {
                        name: "disabled".into(),
                        value: LayoutPropValue::Keyword("true".into()),
                    },
                ],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap();
        assert!(
            r.output.contains("enabled: false"),
            "expected `enabled: false`, got:\n{}",
            r.output
        );
    }

    #[test]
    fn box_with_part_padding_emits_edge_insets_arg() {
        let style = StyleDef {
            component_name: "X".into(),
            parts: vec![PartStyle {
                name: "root".into(),
                base: vec![StyleProp {
                    name: "padding".into(),
                    value: "8".into(),
                }],
                transitions: vec![],
                states: Vec::new(),
            }],
        };
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            LayoutNode {
                tag: "Box".into(),
                part_name: Some("root".into()),
                props: Vec::new(),
                children: Vec::new(),
            },
        );
        let r = from_pipeline(&m, &l, &style).unwrap();
        assert!(
            r.output.contains("padding: const EdgeInsets.all(8)"),
            "expected EdgeInsets.all(8), got:\n{}",
            r.output
        );
    }

    // ================================================================
    // UI31 — HostTable a11y gate + RTL contract (Flutter backend)
    //
    // Mirrors the React (#4143) and HTML (#4156) + WebComponent
    // (#4162) precedents:
    //
    // - **A11y gate**: the lowering must produce Flutter's native
    //   `DataTable` widget (not a hand-rolled `Container`/`Row` mess
    //   that loses screen-reader semantics). The grep test is the
    //   gate.
    // - **RTL gate**: when `dir:` is authored, the `DataTable` is
    //   wrapped in `Directionality(textDirection: ..., child: ...)`.
    //   Allow-list is `ltr|rtl|auto`; unknown keywords drop silently
    //   so an attacker-controlled keyword can't break out of the
    //   format string.
    // ================================================================

    /// Unsupported/empty HostTable shapes retain the visual fallback rather
    /// than making a false native-semantics claim.
    #[test]
    fn ui31_unsupported_host_table_retains_visual_fallback() {
        let m = component("T", vec![], vec![]);
        let l = layout("T", node("HostTable"));
        let r = from_pipeline(&m, &l, &empty_style("T")).unwrap();
        assert!(
            r.output.contains("Column("),
            "HostTable must lower to Column(children: [...]) (UI28-1 / U29-D1), got:\n{}",
            r.output
        );
    }

    /// UI31 §3.1 a11y gate — the canonical dynamic Grid structure lowers to
    /// Flutter's native DataTable/DataColumn/DataRow/DataCell family.
    #[test]
    fn ui31_canonical_dynamic_host_table_uses_native_datatable_widget() {
        let for_prop = |name: &str, value: LayoutPropValue| LayoutProp {
            name: name.into(),
            value,
        };
        let header_cells = node_with(
            "For",
            vec![
                for_prop("each", LayoutPropValue::Expr("headers".into())),
                for_prop("as", LayoutPropValue::Keyword("h".into())),
                for_prop("index", LayoutPropValue::Keyword("ch".into())),
            ],
            vec![node_with(
                "Box",
                vec![],
                vec![node_with(
                    "Text",
                    vec![for_prop("content", LayoutPropValue::Expr("h".into()))],
                    vec![],
                )],
            )],
        );
        let body_cells = node_with(
            "For",
            vec![
                for_prop("each", LayoutPropValue::Keyword("row".into())),
                for_prop("as", LayoutPropValue::Keyword("v".into())),
                for_prop("index", LayoutPropValue::Keyword("c".into())),
            ],
            vec![node_with(
                "Text",
                vec![for_prop("content", LayoutPropValue::Expr("v".into()))],
                vec![],
            )],
        );
        let body_rows = node_with(
            "For",
            vec![
                for_prop("each", LayoutPropValue::Expr("rows".into())),
                for_prop("as", LayoutPropValue::Keyword("row".into())),
                for_prop("index", LayoutPropValue::Keyword("r".into())),
            ],
            vec![node_with("Row", vec![], vec![body_cells])],
        );
        let table = node_with(
            "HostTable",
            vec![],
            vec![
                node_with(
                    "HostTableHead",
                    vec![],
                    vec![node_with("Row", vec![], vec![header_cells])],
                ),
                node_with("HostTableBody", vec![], vec![body_rows]),
            ],
        );
        let r = from_pipeline(
            &component("T", vec![], vec![]),
            &layout("T", table),
            &empty_style("T"),
        )
        .unwrap();

        assert!(r.output.contains("DataTable("), "{}", r.output);
        assert!(
            r.output
                .contains("(headers).isEmpty ? const SizedBox.shrink()"),
            "{}",
            r.output
        );
        assert!(
            r.output.contains("DataColumn(label: Text(h))"),
            "{}",
            r.output
        );
        assert!(r.output.contains("return DataRow("), "{}", r.output);
        assert!(r.output.contains("DataCell(Text(v))"), "{}", r.output);
        assert!(r.output.contains("key: ValueKey(r)"), "{}", r.output);
        assert!(
            !r.output.contains("final ch ="),
            "unused header indices must not be emitted: {}",
            r.output
        );
        assert!(
            !r.output.contains("final c ="),
            "unused cell indices must not be emitted: {}",
            r.output
        );
    }

    /// UI31 §3.2 RTL contract — `dir: rtl` wraps the `DataTable` in
    /// `Directionality(textDirection: TextDirection.rtl, child: ...)`.
    /// Flutter's `Directionality` is the canonical RTL knob; column
    /// ordering inside `DataTable` flips when the ambient text
    /// direction is RTL.
    #[test]
    fn ui31_rtl_host_table_dir_rtl_keyword_wraps_in_directionality() {
        let m = component("T", vec![], vec![]);
        let table = node_with(
            "HostTable",
            vec![LayoutProp {
                name: "dir".into(),
                value: LayoutPropValue::Keyword("rtl".into()),
            }],
            vec![],
        );
        let l = layout("T", table);
        let r = from_pipeline(&m, &l, &empty_style("T")).unwrap();
        assert!(
            r.output.contains("Directionality("),
            "expected Directionality(...) wrapper, got:\n{}",
            r.output
        );
        assert!(
            r.output.contains("textDirection: TextDirection.rtl"),
            "expected textDirection: TextDirection.rtl, got:\n{}",
            r.output
        );
    }

    /// `dir: ltr` wraps with `TextDirection.ltr`. Symmetry with the
    /// `rtl` test; this exists to lock the keyword→enum mapping so
    /// a future refactor can't accidentally invert the polarity.
    #[test]
    fn ui31_rtl_host_table_dir_ltr_keyword_wraps_with_ltr_text_direction() {
        let m = component("T", vec![], vec![]);
        let table = node_with(
            "HostTable",
            vec![LayoutProp {
                name: "dir".into(),
                value: LayoutPropValue::Keyword("ltr".into()),
            }],
            vec![],
        );
        let l = layout("T", table);
        let r = from_pipeline(&m, &l, &empty_style("T")).unwrap();
        assert!(
            r.output.contains("textDirection: TextDirection.ltr"),
            "expected textDirection: TextDirection.ltr, got:\n{}",
            r.output
        );
    }

    /// `dir: auto` is the spec-mandated "let the host decide"
    /// keyword. Flutter has no `TextDirection.auto` enum value —
    /// the right behaviour is to NOT wrap so the ambient
    /// `Directionality` (typically supplied by `MaterialApp`) flows
    /// through unchanged. A wrap with an invented enum value would
    /// not compile.
    #[test]
    fn ui31_rtl_host_table_dir_auto_keyword_does_not_wrap() {
        let m = component("T", vec![], vec![]);
        let table = node_with(
            "HostTable",
            vec![LayoutProp {
                name: "dir".into(),
                value: LayoutPropValue::Keyword("auto".into()),
            }],
            vec![],
        );
        let l = layout("T", table);
        let r = from_pipeline(&m, &l, &empty_style("T")).unwrap();
        assert!(
            !r.output.contains("Directionality("),
            "auto must NOT emit a Directionality wrapper, got:\n{}",
            r.output
        );
        assert!(
            r.output.contains("Column("),
            "HostTable body should render as Column (UI28-1 / U29-D1 — DataTable doesn't fit the For-driven Grid shape), got:\n{}",
            r.output
        );
    }

    /// `dir: slot: layout-direction` interpolates the bound slot
    /// (camel-cased to `layoutDirection`) into the `textDirection:`
    /// position. The slot is expected to be a Dart expression that
    /// evaluates to a `TextDirection`; this is the contract the host
    /// must honour. Slot name goes through `is_safe_dart_identifier`
    /// so it can't smuggle malicious characters into the source.
    #[test]
    fn ui31_rtl_host_table_dir_slot_ref_interpolates_camel_case_identifier() {
        let m = component(
            "T",
            vec![slot("layout-direction", SlotType::Text, true)],
            vec![],
        );
        let table = node_with(
            "HostTable",
            vec![LayoutProp {
                name: "dir".into(),
                value: LayoutPropValue::SlotRef("layout-direction".into()),
            }],
            vec![],
        );
        let l = layout("T", table);
        let r = from_pipeline(&m, &l, &empty_style("T")).unwrap();
        assert!(
            r.output.contains("textDirection: layoutDirection"),
            "expected textDirection: layoutDirection, got:\n{}",
            r.output
        );
    }

    /// Unknown `dir:` keywords (anything outside the `ltr|rtl|auto`
    /// allow-list) MUST drop silently. This is the security gate: an
    /// attacker-controlled keyword can't sneak `child: pwn(),` style
    /// payloads into the generated Dart source because it never
    /// reaches the format string. The bare `DataTable` still renders.
    #[test]
    fn ui31_rtl_host_table_unknown_dir_keyword_drops_silently() {
        let m = component("T", vec![], vec![]);
        let table = node_with(
            "HostTable",
            vec![LayoutProp {
                name: "dir".into(),
                value: LayoutPropValue::Keyword("rtl, child: pwn()".into()),
            }],
            vec![],
        );
        let l = layout("T", table);
        let r = from_pipeline(&m, &l, &empty_style("T")).unwrap();
        assert!(
            !r.output.contains("pwn()"),
            "unknown keyword payload must not appear, got:\n{}",
            r.output
        );
        assert!(
            !r.output.contains("Directionality("),
            "unknown keyword must NOT wrap, got:\n{}",
            r.output
        );
        assert!(
            r.output.contains("Column("),
            "HostTable body should render as Column (UI28-1 / U29-D1 — DataTable doesn't fit the For-driven Grid shape), got:\n{}",
            r.output
        );
    }

    /// Regression guard — `HostTable` with no `dir:` prop emits the
    /// bare `DataTable` without a `Directionality` wrapper. A future
    /// refactor that always-wraps would break authors who rely on
    /// inheriting from an ancestor `Directionality` (typically
    /// supplied by `MaterialApp`).
    #[test]
    fn ui31_rtl_host_table_without_dir_prop_does_not_wrap() {
        let m = component("T", vec![], vec![]);
        let l = layout("T", node("HostTable"));
        let r = from_pipeline(&m, &l, &empty_style("T")).unwrap();
        assert!(
            !r.output.contains("Directionality("),
            "no Directionality wrapper expected when dir is absent, got:\n{}",
            r.output
        );
        assert!(
            r.output.contains("Column("),
            "HostTable should render as Column (UI28-1 / U29-D1), got:\n{}",
            r.output
        );
    }

    // =================================================================
    // UI32-K-flutter — `--emit-project` Flutter shell tests
    //
    // Covers UI32 spec §3.1-§3.8 per-PR gates:
    //   §3.4 Composable     : default options = no project shell.
    //   §3.5 Banner          : every emitted file starts with banner.
    //   §3.1 Reproducible    : two runs produce byte-identical output.
    //   §3.6.1 Validation    : invalid pub name → fail-loud error.
    //   §3.6.2 Flutter row   : derived name satisfies Dart pub RFC.
    //   §3.6.3 Pinning       : pubspec.yaml contains pinned SDKs.
    //   §3.7 Output paths    : only the spec §2.2 enumeration.
    //   §3.8 No env reads    : no /Users/, $HOME, etc. in output.
    // =================================================================

    #[test]
    fn ui32_emit_project_false_is_backward_compatible_with_from_pipeline() {
        let m = component("X", vec![], vec![]);
        let l = layout("X", node("Box"));
        let s = empty_style("X");

        let legacy = from_pipeline(&m, &l, &s).unwrap();
        let extended = from_pipeline_with_options(&m, &l, &s, &EmitOptions::default()).unwrap();

        assert_eq!(legacy.output, extended.output, ".dart bytes diverged");
        assert_eq!(legacy.component_name, extended.component_name);
        assert!(
            extended.project.is_none(),
            "default options must NOT emit a project shell"
        );
    }

    #[test]
    fn ui32_emit_project_true_returns_project_files() {
        let m = component("Hello", vec![], vec![]);
        let l = layout("Hello", node("Box"));
        let s = empty_style("Hello");
        let opts = EmitOptions {
            emit_project: true,
            ..EmitOptions::default()
        };
        let r = from_pipeline_with_options(&m, &l, &s, &opts).unwrap();
        assert!(
            r.project.is_some(),
            "emit_project: true must produce a shell"
        );
    }

    #[test]
    fn native_complete_shell_requires_runtime_props_without_samples() {
        let mut count = slot("count", SlotType::Number, false);
        count.default = Some(SlotDefault::Number(3.0));
        let m = component(
            "Card",
            vec![
                slot("label", SlotType::Text, true),
                slot("subtitle", SlotType::Text, false),
                count,
            ],
            vec![],
        );
        let l = layout("Card", node("Box"));
        let opts = EmitOptions {
            emit_project: true,
            require_runtime: true,
            ..EmitOptions::default()
        };
        let project = from_pipeline_with_options(&m, &l, &empty_style("Card"), &opts)
            .unwrap()
            .project
            .expect("strict project shell");

        assert!(project
            .main_dart
            .contains("this.mosaicHostLoader = MosaicHost.loadRequired"));
        assert!(project.main_dart.contains("final MosaicHost? mosaicHost"));
        assert!(project.main_dart.contains("bool _hostReady = false"));
        assert!(project
            .main_dart
            .contains("final host = providedHost ?? widget.mosaicHostLoader()"));
        assert!(project
            .main_dart
            .contains("final providedHost = _usedProvidedHost ? null : widget.mosaicHost"));
        assert!(project.main_dart.contains("on Object catch (error)"));
        assert!(project
            .main_dart
            .contains("key: const Key('mosaic-startup-loading')"));
        assert!(project
            .main_dart
            .contains("key: const Key('mosaic-startup-failure')"));
        assert!(project.main_dart.contains("Card could not start"));
        assert!(project
            .main_dart
            .contains("Your saved tasks have not been changed. Retrying is safe."));
        assert!(project
            .main_dart
            .contains("key: const Key('mosaic-startup-retry')"));
        assert!(project.main_dart.contains("onPressed: _retryStartup"));
        assert!(project.main_dart.contains("previousHost?.dispose()"));
        assert!(project.main_dart.contains("response.containsKey('props')"));
        assert!(project
            .main_dart
            .contains("mosaicRequiredString(_hostProps, \"label\")"));
        assert!(project
            .main_dart
            .contains("mosaicOptionalString(_hostProps, \"subtitle\")"));
        assert!(project
            .main_dart
            .contains("mosaicOptionalDouble(_hostProps, \"count\") ?? 3.0"));
        assert!(project.main_dart.contains("Starting Card"));
        assert!(project
            .main_dart
            .contains("child: const CircularProgressIndicator()"));
        assert!(!project.main_dart.contains(": const Semantics("));
        assert!(project.main_dart.contains("return value;"));
        assert!(project.main_dart.contains("MosaicHost? _mosaicHost"));
        assert!(project.main_dart.contains("_mosaicHost?.dispose()"));
        assert!(!project.main_dart.contains("debugPrint(\"event:"));
        assert!(!project.main_dart.contains("Sample Label"));
        assert!(project
            .mosaic_host_dart
            .contains("static MosaicHost loadRequired()"));
        assert!(project
            .readme
            .contains("requires Mosaic's standard Rust application runtime"));
        assert!(project
            .readme
            .contains("never substitutes preview/sample values"));
    }

    /// UI48 ENV4 (§7.8): the strict shell observes the window through
    /// MaterialApp's builder and hands each change to the host, which dedupes,
    /// sends and answers.
    #[test]
    fn native_complete_shell_reports_its_environment_to_the_runtime() {
        let m = component("Card", vec![slot("label", SlotType::Text, true)], vec![]);
        let opts = EmitOptions {
            emit_project: true,
            require_runtime: true,
            ..EmitOptions::default()
        };
        let project = from_pipeline_with_options(
            &m,
            &layout("Card", node("Box")),
            &empty_style("Card"),
            &opts,
        )
        .unwrap()
        .project
        .expect("strict project shell");
        let main = &project.main_dart;

        // Observed below MaterialApp's MediaQuery, for every route.
        assert!(
            main.contains("      themeMode: ThemeMode.system,\n      builder: _observeEnvironment,\n"),
            "{main}"
        );
        assert!(main.contains("Widget _observeEnvironment(BuildContext context, Widget? child) {"));
        // The aspects the report needs, through the host's reducer.
        assert!(main.contains("final size = MediaQuery.sizeOf(context);"));
        assert!(main.contains(
            "_environment = MosaicHost.environmentReport(\n      size.width,\n      size.height,\n      MediaQuery.platformBrightnessOf(context) == Brightness.dark,\n      reduceMotion: MediaQuery.disableAnimationsOf(context),\n    );"
        ));
        assert!(main.contains("return child ?? const SizedBox.shrink();"));
        // Never during build: after the frame, one queued at a time.
        let observe = main.find("Widget _observeEnvironment(").unwrap();
        let queue = main[observe..].find("_queueEnvironmentReport();").unwrap() + observe;
        let report_call = main[observe..].find("host.reportEnvironment(").unwrap() + observe;
        assert!(queue < report_call, "{main}");
        assert!(main.contains("if (_environmentReportQueued) return;"));
        assert!(main.contains(
            "WidgetsBinding.instance.addPostFrameCallback((_) {\n      _environmentReportQueued = false;\n      _reportEnvironment();\n    });"
        ));
        assert_eq!(main.matches("builder: _observeEnvironment").count(), 1);
        // Nothing before the runtime is up and showing.
        assert!(main.contains(
            "if (!mounted) {\n      mosaicNativeDiagnostic('environment_report', 'unmounted');"
        ));
        assert!(main.contains(
            "if (!_hostReady) {\n      mosaicNativeDiagnostic('environment_report', 'host_not_ready');"
        ));
        assert!(main.contains(
            "if (host == null) {\n      mosaicNativeDiagnostic('environment_report', 'host_absent');"
        ));
        assert!(main.contains(
            "if (environment == null) {\n      mosaicNativeDiagnostic('environment_report', 'environment_absent');"
        ));
        // An answer with props is shown like an event's; a failure is only
        // logged and never reaches the startup-failure screen.
        let body = &main[main.find("void _reportEnvironment() {").unwrap()..];
        let body = &body[..body.find("\n  }\n").unwrap()];
        assert!(body.contains("final answer = host.reportEnvironment(environment);"));
        assert!(body.contains(
            "if (answer == null) {\n        mosaicNativeDiagnostic('environment_report', 'returned_no_visible_change');\n        return;\n      }"
        ));
        assert!(body.contains("if (answer['props'] is Map) {\n        _applyMosaicResponse(answer);"));
        assert!(body.contains("debugPrint('host error: $error');"));
        assert!(body.contains("} on Object catch (error) {"));
        assert!(!body.contains("_showStartupFailure"), "{body}");

        // The emit-only placeholder host answers both calls, so the shell
        // type-checks before the builder installs the standard binding.
        assert!(project
            .mosaic_host_dart
            .contains("  static Map<String, String> environmentReport(\n"));
        assert!(main.contains("mosaicNativeDiagnostic('environment_report', 'dart_attempted');"));
        assert!(project
            .mosaic_host_dart
            .contains("void mosaicNativeDiagnostic(String stage, String result) {}"));
        assert!(project.mosaic_host_dart.contains(
            "  Map<String, Object?>? reportEnvironment(Map<String, String> environment) => null;\n"
        ));
    }

    /// A sample-props shell has no runtime to tell, and its host may be a
    /// package's own (Venture's replaces `mosaic_host.dart`), so it does not
    /// observe and its placeholder host is unchanged.
    #[test]
    fn only_the_native_complete_shell_observes_the_environment() {
        let m = component("Card", vec![slot("label", SlotType::Text, true)], vec![]);
        let opts = EmitOptions {
            emit_project: true,
            ..EmitOptions::default()
        };
        let project = from_pipeline_with_options(
            &m,
            &layout("Card", node("Box")),
            &empty_style("Card"),
            &opts,
        )
        .unwrap()
        .project
        .expect("sample project shell");
        assert!(!project.main_dart.contains("Environment"), "{}", project.main_dart);
        assert!(!project.mosaic_host_dart.contains("Environment"));
    }

    #[test]
    fn native_complete_shell_rebuilds_nested_json_lists_with_declared_types() {
        let required_rows = slot(
            "required-rows",
            SlotType::List(Box::new(ListInnerType::List(Box::new(ListInnerType::Text)))),
            true,
        );
        let optional_cube = slot(
            "optional-cube",
            SlotType::List(Box::new(ListInnerType::List(Box::new(
                ListInnerType::List(Box::new(ListInnerType::Number)),
            )))),
            false,
        );
        let model = component("Grid", vec![required_rows, optional_cube], vec![]);
        let project = from_pipeline_with_options(
            &model,
            &layout("Grid", node("Box")),
            &empty_style("Grid"),
            &EmitOptions {
                emit_project: true,
                require_runtime: true,
                ..EmitOptions::default()
            },
        )
        .unwrap()
        .project
        .expect("strict project shell");

        assert!(project.main_dart.contains(
            "mosaicRequiredNestedList<List<String>>(_hostProps, \"required-rows\", \
             (value, path) => _mosaicDecodeList<String>(value, path, _mosaicDecodeString))"
        ));
        assert!(project.main_dart.contains(
            "mosaicOptionalNestedList<List<List<double>>>(_hostProps, \"optional-cube\", \
             (value, path) => _mosaicDecodeList<List<double>>(value, path, \
             (value, path) => _mosaicDecodeList<double>(value, path, _mosaicDecodeDouble)))"
        ));
        assert!(project.main_dart.contains("'$path[$index]'"));
        assert!(project
            .main_dart
            .contains("throw StateError(\"Mosaic runtime prop '$path' is not a list\")"));
        assert!(!project
            .main_dart
            .contains("mosaicRequiredValue<List<List<String>>>"));
    }

    #[test]
    fn ui32_every_emitted_side_file_carries_auto_generated_banner() {
        let m = component("Hello", vec![], vec![]);
        let l = layout("Hello", node("Box"));
        let s = empty_style("Hello");
        let opts = EmitOptions {
            emit_project: true,
            ..EmitOptions::default()
        };
        let proj = from_pipeline_with_options(&m, &l, &s, &opts)
            .unwrap()
            .project
            .expect("project shell expected");

        // YAML uses `#` for comments.
        assert!(
            proj.pubspec_yaml.starts_with("# AUTO-GENERATED"),
            "pubspec.yaml must START with `# AUTO-GENERATED`, got:\n{}",
            &proj.pubspec_yaml[..80.min(proj.pubspec_yaml.len())]
        );
        // Dart uses `//` for line comments.
        assert!(
            proj.main_dart.starts_with("// AUTO-GENERATED"),
            "lib/main.dart must START with `// AUTO-GENERATED`"
        );
        assert!(
            proj.mosaic_host_dart.starts_with("// AUTO-GENERATED"),
            "lib/mosaic_host.dart must START with `// AUTO-GENERATED`"
        );
        assert!(
            proj.analysis_options_yaml.starts_with("# AUTO-GENERATED"),
            "analysis_options.yaml must START with `# AUTO-GENERATED`"
        );
        assert!(
            proj.widget_test_dart.starts_with("// AUTO-GENERATED"),
            "test/widget_test.dart must START with `// AUTO-GENERATED`"
        );
        // README uses HTML-comment syntax.
        assert!(
            proj.readme.starts_with("<!-- AUTO-GENERATED"),
            "README.md must START with banner"
        );
    }

    #[test]
    fn ui32_emit_project_is_byte_deterministic() {
        let m = component("Deterministic", vec![], vec![]);
        let l = layout("Deterministic", node("Box"));
        let s = empty_style("Deterministic");
        let opts = EmitOptions {
            emit_project: true,
            ..EmitOptions::default()
        };

        let a = from_pipeline_with_options(&m, &l, &s, &opts).unwrap();
        let b = from_pipeline_with_options(&m, &l, &s, &opts).unwrap();
        assert_eq!(a.output, b.output, ".dart is not deterministic");
        assert_eq!(a.project, b.project, "project shell is not deterministic");
    }

    /// §3.6.1 + §3.6.2 Flutter row. Invalid Dart pub name (uppercase,
    /// hyphen, leading underscore/digit) MUST fail-loud, not silently
    /// substitute.
    #[test]
    fn ui32_invalid_explicit_pub_name_returns_error() {
        let m = component("X", vec![], vec![]);
        let l = layout("X", node("Box"));
        let s = empty_style("X");
        let opts = EmitOptions {
            emit_project: true,
            package_name: Some("Mosaic-Grid".to_string()), // uppercase + hyphen
            ..EmitOptions::default()
        };

        let err =
            from_pipeline_with_options(&m, &l, &s, &opts).expect_err("invalid pub name must error");
        let msg = format!("{err}");
        assert!(
            msg.contains("Mosaic-Grid") && msg.contains("pub naming convention"),
            "expected Dart pub RFC violation error, got: {msg}"
        );
    }

    /// §3.6.2 Flutter row: PascalCase component name → snake_case pub
    /// name + `mosaic_` prefix.
    #[test]
    fn ui32_derived_pub_name_snake_cases_pascalcase() {
        let m = component("ProfileCard", vec![], vec![]);
        let l = layout("ProfileCard", node("Box"));
        let s = empty_style("ProfileCard");
        let opts = EmitOptions {
            emit_project: true,
            ..EmitOptions::default()
        };
        let proj = from_pipeline_with_options(&m, &l, &s, &opts)
            .unwrap()
            .project
            .unwrap();
        assert!(
            proj.pubspec_yaml.contains("name: mosaic_profile_card"),
            "expected `mosaic_profile_card` pub name, got:\n{}",
            proj.pubspec_yaml
        );
    }

    /// §3.6.3 Pinning. pubspec.yaml carries the default pinned
    /// SDK ranges verbatim.
    #[test]
    fn ui32_pubspec_carries_pinned_default_sdks_exactly() {
        let m = component("X", vec![], vec![]);
        let l = layout("X", node("Box"));
        let s = empty_style("X");
        let opts = EmitOptions {
            emit_project: true,
            ..EmitOptions::default()
        };
        let proj = from_pipeline_with_options(&m, &l, &s, &opts)
            .unwrap()
            .project
            .unwrap();
        assert!(
            proj.pubspec_yaml.contains("sdk: '>=3.5.0 <4.0.0'"),
            "expected Dart SDK pin, got:\n{}",
            proj.pubspec_yaml
        );
        assert!(
            proj.pubspec_yaml.contains("flutter: '>=3.32.0 <4.0.0'"),
            "expected Flutter SDK pin, got:\n{}",
            proj.pubspec_yaml
        );
        assert!(
            proj.pubspec_yaml
                .contains("flutter_lints: '>=6.0.0 <7.0.0'"),
            "expected analyzer dependency, got:\n{}",
            proj.pubspec_yaml
        );
        assert!(proj.readme.contains("Flutter SDK 3.32+"));
    }

    /// §3.7 Output paths tripwire.
    #[test]
    fn ui32_project_files_struct_exposes_complete_flutter_bootstrap_files() {
        let m = component("X", vec![], vec![]);
        let l = layout("X", node("Box"));
        let s = empty_style("X");
        let opts = EmitOptions {
            emit_project: true,
            ..EmitOptions::default()
        };
        let proj = from_pipeline_with_options(&m, &l, &s, &opts)
            .unwrap()
            .project
            .unwrap();
        let ProjectFiles {
            pubspec_yaml,
            analysis_options_yaml,
            main_dart,
            mosaic_host_dart,
            widget_test_dart,
            readme,
        } = proj;
        assert!(!pubspec_yaml.is_empty(), "pubspec.yaml empty");
        assert!(
            !analysis_options_yaml.is_empty(),
            "analysis_options.yaml empty"
        );
        assert!(!main_dart.is_empty(), "lib/main.dart empty");
        assert!(!mosaic_host_dart.is_empty(), "lib/mosaic_host.dart empty");
        assert!(!widget_test_dart.is_empty(), "test/widget_test.dart empty");
        assert!(!readme.is_empty(), "README.md empty");
    }

    #[test]
    fn generated_widget_test_uses_actual_pub_name_and_mosaic_app() {
        let m = component("ProfileCard", vec![], vec![]);
        let project = from_pipeline_with_options(
            &m,
            &layout("ProfileCard", node("Box")),
            &empty_style("ProfileCard"),
            &EmitOptions {
                emit_project: true,
                ..EmitOptions::default()
            },
        )
        .unwrap()
        .project
        .unwrap();

        assert!(project
            .widget_test_dart
            .contains("package:mosaic_profile_card/main.dart"));
        assert!(project
            .widget_test_dart
            .contains("tester.pumpWidget(const MosaicApp())"));
        assert!(!project.widget_test_dart.contains("MyApp"));
        assert!(!project.main_dart.contains("_hostProps"));
        assert!(project
            .analysis_options_yaml
            .contains("include: package:flutter_lints/flutter.yaml"));
    }

    #[test]
    fn runtime_required_widget_test_does_not_load_native_runtime() {
        let m = component("ProfileCard", vec![], vec![]);
        let project = from_pipeline_with_options(
            &m,
            &layout("ProfileCard", node("Box")),
            &empty_style("ProfileCard"),
            &EmitOptions {
                emit_project: true,
                require_runtime: true,
                ..EmitOptions::default()
            },
        )
        .unwrap()
        .project
        .unwrap();

        assert!(project
            .widget_test_dart
            .contains("expect(MosaicApp, isNotNull)"));
        assert!(!project.widget_test_dart.contains("loadRequired"));
        assert!(!project.widget_test_dart.contains("pumpWidget"));
        assert!(!project.main_dart.contains("_hostProps"));
    }

    #[test]
    fn ui32_emitted_files_contain_no_environment_specific_strings() {
        let m = component("X", vec![], vec![]);
        let l = layout("X", node("Box"));
        let s = empty_style("X");
        let opts = EmitOptions {
            emit_project: true,
            ..EmitOptions::default()
        };
        let proj = from_pipeline_with_options(&m, &l, &s, &opts)
            .unwrap()
            .project
            .unwrap();
        let all = format!("{}\n{}\n{}", proj.pubspec_yaml, proj.main_dart, proj.readme);
        for banned in ["/Users/", "/home/", "C:\\Users\\", "$HOME"] {
            assert!(
                !all.contains(banned),
                "emitted shell contains environment-specific fragment `{banned}`"
            );
        }
    }

    /// lib/main.dart mounts the component as the MaterialApp's
    /// home widget. Verify the package-local import + constructor
    /// invocation.
    #[test]
    fn ui32_main_dart_mounts_component_in_material_app_home() {
        let m = component("MyWidget", vec![], vec![]);
        let l = layout("MyWidget", node("Box"));
        let s = empty_style("MyWidget");
        let opts = EmitOptions {
            emit_project: true,
            ..EmitOptions::default()
        };
        let proj = from_pipeline_with_options(&m, &l, &s, &opts)
            .unwrap()
            .project
            .unwrap();
        assert!(
            proj.main_dart.contains("import 'MyWidget.dart';"),
            "main.dart must import the component from lib/, got:\n{}",
            proj.main_dart
        );
        assert!(
            proj.main_dart.contains("MyWidget("),
            "main.dart must invoke MyWidget constructor"
        );
        assert!(
            proj.main_dart.contains("import 'mosaic_host.dart';"),
            "main.dart must import the optional Mosaic host hook"
        );
        assert!(
            proj.main_dart.contains("MosaicHost.load()"),
            "main.dart must load the optional Mosaic host"
        );
        assert!(
            proj.main_dart
                .contains("class MosaicApp extends StatefulWidget")
                && proj
                    .main_dart
                    .contains("const MosaicApp({super.key, this.mosaicHost})")
                && proj
                    .main_dart
                    .contains("widget.mosaicHost ?? MosaicHost.load()"),
            "main.dart must expose host injection for direct shell acceptance"
        );
        assert!(
            proj.readme
                .contains("flutter create --platforms=macos,windows,linux ."),
            "README must document the platform-runner bootstrap"
        );
        assert!(
            proj.main_dart
                .contains("_queueMosaicResponse(_mosaicHost?.props())"),
            "main.dart must hydrate initial props through the Mosaic host"
        );
        assert!(
            proj.main_dart.contains(
                "_mosaicHost?.setPropsChangedHandler(() =>\n        _queueMosaicResponse(_mosaicHost.props()))"
            ),
            "main.dart must subscribe to host-owned page interaction updates"
        );
        assert!(
            proj.main_dart
                .contains("final response = _mosaicHost?.handleEvent(event.mosaicEnvelope);"),
            "main.dart must forward Mosaic event envelopes to the host"
        );
        assert!(
            proj.main_dart
                .contains("debugPrint(\"event: ${event.mosaicEnvelope}\");"),
            "main.dart must keep a sample fallback when no host is installed"
        );
        assert!(
            proj.main_dart.contains("MaterialApp("),
            "main.dart must wrap in MaterialApp"
        );
        assert!(
            proj.mosaic_host_dart
                .contains("static MosaicHost? load() => null;"),
            "default mosaic_host.dart must be a no-op hook"
        );
        assert!(
            proj.mosaic_host_dart
                .contains("FutureOr<Map<String, Object?>?> handleEvent"),
            "default mosaic_host.dart must allow async host responses"
        );
        assert!(
            proj.mosaic_host_dart
                .contains("void setPropsChangedHandler(void Function()? handler) {}"),
            "default mosaic_host.dart must expose optional prop-change notifications"
        );
    }

    #[test]
    fn ui32_main_dart_passes_sample_slot_values_to_component() {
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
                slot(
                    "tags",
                    SlotType::List(Box::new(mosmodel_compiler::ListInnerType::Text)),
                    true,
                ),
            ],
            vec![],
        );
        let l = layout("ProfileCard", node("Box"));
        let s = empty_style("ProfileCard");
        let opts = EmitOptions {
            emit_project: true,
            ..EmitOptions::default()
        };
        let proj = from_pipeline_with_options(&m, &l, &s, &opts)
            .unwrap()
            .project
            .unwrap();

        assert!(proj.main_dart.contains("ProfileCard("));
        assert!(proj
            .main_dart
            .contains("displayName: mosaicString(_hostProps, \"display-name\", \"Ada\"),"));
        assert!(proj
            .main_dart
            .contains("age: mosaicDouble(_hostProps, \"age\", 0.0),"));
        assert!(proj
            .main_dart
            .contains("isActive: mosaicBoolean(_hostProps, \"is-active\", false),"));
        assert!(proj
            .main_dart
            .contains("avatarUrl: mosaicString(_hostProps, \"avatar-url\", \"sample-image\"),"));
        assert!(proj
            .main_dart
            .contains("accent: mosaicString(_hostProps, \"accent\", \"#808080\"),"));
        assert!(proj
            .main_dart
            .contains("tags: mosaicStringList(_hostProps, \"tags\"),"));
        assert!(proj.main_dart.contains("_queueMosaicResponse(response);"));
    }

    /// Truth table for is_valid_dart_pub_name.
    #[test]
    fn ui32_is_valid_dart_pub_name_truth_table() {
        // Accepts (lowercase + underscores + digits, starts with letter)
        assert!(is_valid_dart_pub_name("foo"));
        assert!(is_valid_dart_pub_name("foo_bar"));
        assert!(is_valid_dart_pub_name("mosaic_grid"));
        assert!(is_valid_dart_pub_name("foo123"));
        assert!(is_valid_dart_pub_name("a"));
        // Rejects
        assert!(!is_valid_dart_pub_name(""));
        assert!(!is_valid_dart_pub_name("Foo")); // uppercase
        assert!(!is_valid_dart_pub_name("foo-bar")); // hyphen
        assert!(!is_valid_dart_pub_name("_foo")); // leading underscore
        assert!(!is_valid_dart_pub_name("1foo")); // leading digit
        assert!(!is_valid_dart_pub_name("foo bar")); // space
        assert!(!is_valid_dart_pub_name("foo.bar")); // dot (Dart pub rejects)
        assert!(!is_valid_dart_pub_name(&"a".repeat(65))); // over 64 char limit
    }

    // =====================================================================
    // UI29-FU / Phase 2 — Flutter For / If / Else lowering
    //
    // These tests pin the Dart shapes emitted for the three control-flow
    // primitives. The grammar already accepts For / If / Else (UI29 §3.1
    // and §3.2); UI28-1 §6.2 calls out that the Flutter emitter was a
    // placeholder until this PR, blocking mosaic-pkg-grid v0.2.0 on the
    // Flutter backend.
    // =====================================================================

    // ----- Helpers (control-flow specific) -----------------------------------

    fn for_node(
        each_value: LayoutPropValue,
        as_name: &str,
        index_name: Option<&str>,
        body: Vec<LayoutNode>,
    ) -> LayoutNode {
        let mut props = vec![
            LayoutProp {
                name: "each".into(),
                value: each_value,
            },
            LayoutProp {
                name: "as".into(),
                value: LayoutPropValue::Keyword(as_name.into()),
            },
        ];
        if let Some(idx) = index_name {
            props.push(LayoutProp {
                name: "index".into(),
                value: LayoutPropValue::Keyword(idx.into()),
            });
        }
        LayoutNode {
            tag: "For".into(),
            part_name: None,
            props,
            children: body,
        }
    }

    fn if_node(when_value: LayoutPropValue, body: Vec<LayoutNode>) -> LayoutNode {
        LayoutNode {
            tag: "If".into(),
            part_name: None,
            props: vec![LayoutProp {
                name: "when".into(),
                value: when_value,
            }],
            children: body,
        }
    }

    fn else_node(body: Vec<LayoutNode>) -> LayoutNode {
        LayoutNode {
            tag: "Else".into(),
            part_name: None,
            props: vec![],
            children: body,
        }
    }

    fn text_node(content: &str) -> LayoutNode {
        LayoutNode {
            tag: "Text".into(),
            part_name: None,
            props: vec![LayoutProp {
                name: "content".into(),
                value: LayoutPropValue::String(content.into()),
            }],
            children: vec![],
        }
    }

    // ----- For: slot-ref each, as-only (no index) ---------------------------

    #[test]
    fn for_with_slot_ref_each_and_as_only_emits_simple_map_to_list() {
        // For ( each: slot: rows , as: r ) { Text(content: "x") }
        let m = component("X", vec![slot("rows", SlotType::Text, true)], vec![]);
        let l = layout(
            "X",
            for_node(
                LayoutPropValue::SlotRef("rows".into()),
                "r",
                None,
                vec![text_node("x")],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).expect("ok");
        let out = &r.output;
        // SlotRef lowers via to_camel_case_first_lower; "rows" stays "rows".
        assert!(
            out.contains("Column(children: rows.map((_) =>"),
            "expected unindexed map form, got:\n{}",
            out
        );
        // No ValueKey when index is absent.
        assert!(
            !out.contains("ValueKey"),
            "did not expect ValueKey without index: binding, got:\n{}",
            out
        );
    }

    // ----- For: with index — emits KeyedSubtree(ValueKey(i), child: ...) ----

    #[test]
    fn for_with_index_binding_emits_keyed_subtree_for_stable_keys() {
        // For ( each: slot: rows , as: row , index: r ) { Text(content: "x") }
        let m = component("X", vec![slot("rows", SlotType::Text, true)], vec![]);
        let l = layout(
            "X",
            for_node(
                LayoutPropValue::SlotRef("rows".into()),
                "row",
                Some("r"),
                vec![text_node("x")],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).expect("ok");
        let out = &r.output;
        assert!(
            out.contains("rows.asMap().entries.map((entry)"),
            "expected enumerated map form, got:\n{}",
            out
        );
        assert!(
            out.contains("final r = entry.key;"),
            "expected `final r = entry.key;`, got:\n{}",
            out
        );
        assert!(!out.contains("final row = entry.value;"));
        assert!(
            out.contains("KeyedSubtree(key: ValueKey(r)"),
            "expected stable KeyedSubtree per UI28-1 §5, got:\n{}",
            out
        );
    }

    // ----- For: Expr each — passes through verbatim -------------------------

    #[test]
    fn for_with_expr_each_passes_through_expression_text() {
        // For ( each: <expr 'cols.visible'> , as: c ) { Text(...) }
        // The validator accepts Expr; the emitter passes it through.
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            for_node(
                LayoutPropValue::Expr("cols.visible".into()),
                "c",
                None,
                vec![text_node("col")],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).expect("ok");
        assert!(
            r.output
                .contains("Column(children: cols.visible.map((_) =>"),
            "expected the Expr text verbatim as the collection, got:\n{}",
            r.output
        );
    }

    // ----- For: kebab-case binding names lower to camelCase ---------------

    #[test]
    fn for_with_kebab_case_index_name_lowers_to_camel_case() {
        // For ( each: ... , as: row-data , index: row-idx ) { Text(...) }
        // The Dart-side bindings must be camelCase identifiers — not raw
        // kebab-case (which is illegal Dart syntax).
        let m = component("X", vec![slot("rows", SlotType::Text, true)], vec![]);
        let l = layout(
            "X",
            for_node(
                LayoutPropValue::SlotRef("rows".into()),
                "row-data",
                Some("row-idx"),
                vec![text_node("x")],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).expect("ok");
        let out = &r.output;
        assert!(out.contains("final rowIdx = entry.key;"));
        assert!(!out.contains("final rowData = entry.value;"));
        assert!(out.contains("ValueKey(rowIdx)"));
    }

    // ----- If: standalone (no Else) -----------------------------------------

    #[test]
    fn if_standalone_emits_ternary_with_sizedbox_else() {
        // If ( when: slot: editing ) { Text("yes") }   — no Else
        let m = component("X", vec![slot("editing", SlotType::Bool, true)], vec![]);
        let l = layout(
            "X",
            if_node(
                LayoutPropValue::SlotRef("editing".into()),
                vec![text_node("yes")],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).expect("ok");
        let out = &r.output;
        assert!(
            out.contains("((_mosaicTruthy(editing)) ?"),
            "expected ternary on the camelCased slot ref, got:\n{}",
            out
        );
        assert!(
            out.contains(": const SizedBox.shrink())"),
            "expected SizedBox.shrink() in the empty-else branch, got:\n{}",
            out
        );
    }

    // ----- If + Else inside a Box: sibling pairing fires --------------------

    #[test]
    fn if_else_pair_inside_container_emits_full_ternary() {
        // Box {
        //   If ( when: slot: editing ) { Text("editor") }
        //   Else                       { Text("display") }
        // }
        // This shape mirrors Cell.mll exactly.
        let m = component("X", vec![slot("editing", SlotType::Bool, true)], vec![]);
        let l = layout(
            "X",
            node_with(
                "Box",
                vec![],
                vec![
                    if_node(
                        LayoutPropValue::SlotRef("editing".into()),
                        vec![text_node("editor")],
                    ),
                    else_node(vec![text_node("display")]),
                ],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).expect("ok");
        let out = &r.output;
        assert!(
            out.contains("((_mosaicTruthy(editing)) ?"),
            "expected the conditional ternary, got:\n{}",
            out
        );
        assert!(
            out.contains("Text(\"editor\")"),
            "expected the then-branch Text widget, got:\n{}",
            out
        );
        assert!(
            out.contains("Text(\"display\")"),
            "expected the else-branch Text widget instead of SizedBox, got:\n{}",
            out
        );
        // The post-Else SizedBox fallback must NOT appear when an Else is paired.
        assert!(
            !out.contains("SizedBox.shrink"),
            "did not expect a fallback SizedBox.shrink when Else was paired, got:\n{}",
            out
        );
    }

    /// mosaic-emit-flutter issue #13429: a toggled panel — e.g. Notes'
    /// real `notes-editor`/`notes-empty` pair, "show the editor when a
    /// note is selected, else an empty-state message" — commonly declares
    /// the SAME `flex-grow` on both branches so the panel keeps the same
    /// layout weight either way. As a direct `Row` child, that ternary
    /// must be wrapped in `Expanded`, the same as a plain (non-conditional)
    /// flex-grow child already is.
    #[test]
    fn if_else_pair_as_direct_row_child_with_flex_grow_wraps_in_expanded() {
        let m = component("X", vec![slot("editing", SlotType::Bool, true)], vec![]);
        let style = StyleDef {
            component_name: "X".into(),
            parts: vec![
                PartStyle {
                    name: "editor".into(),
                    base: vec![StyleProp {
                        name: "flex-grow".into(),
                        value: "1".into(),
                    }],
                    transitions: vec![],
                    states: Vec::new(),
                },
                PartStyle {
                    name: "empty".into(),
                    base: vec![StyleProp {
                        name: "flex-grow".into(),
                        value: "1".into(),
                    }],
                    transitions: vec![],
                    states: Vec::new(),
                },
            ],
        };
        let l = layout(
            "X",
            node_with(
                "Row",
                vec![],
                vec![
                    if_node(
                        LayoutPropValue::SlotRef("editing".into()),
                        vec![LayoutNode {
                            tag: "Column".into(),
                            part_name: Some("editor".into()),
                            props: vec![],
                            children: vec![text_node("editor")],
                        }],
                    ),
                    else_node(vec![LayoutNode {
                        tag: "Column".into(),
                        part_name: Some("empty".into()),
                        props: vec![],
                        children: vec![text_node("empty")],
                    }]),
                ],
            ),
        );
        let r = from_pipeline(&m, &l, &style).expect("ok");
        let out = &r.output;
        assert!(
            out.contains("Expanded(flex: 1, child: (_mosaicTruthy(editing)) ?"),
            "expected the If/Else ternary wrapped in Expanded, got:\n{out}"
        );
        assert!(out.contains("Text(\"editor\")"), "got:\n{out}");
        assert!(out.contains("Text(\"empty\")"), "got:\n{out}");
    }

    /// #13725: a multi-widget conditional branch introduces a Column. Nested
    /// conditionals inside that branch must not inherit the outer Row context,
    /// or their HostInput branches emit Expanded widgets under the Column and
    /// fail at runtime with unbounded vertical constraints.
    #[test]
    fn nested_if_inside_row_branch_column_resets_direct_row_context() {
        let m = component(
            "Composer",
            vec![
                slot("outer", SlotType::Bool, true),
                slot("inner", SlotType::Bool, true),
                slot("value", SlotType::Text, true),
            ],
            vec![],
        );
        let input = || LayoutNode {
            tag: "HostInput".into(),
            part_name: Some("input".into()),
            props: vec![LayoutProp {
                name: "value".into(),
                value: LayoutPropValue::SlotRef("value".into()),
            }],
            children: vec![],
        };
        let style = StyleDef {
            component_name: "Composer".into(),
            parts: vec![PartStyle {
                name: "input".into(),
                base: vec![
                    StyleProp {
                        name: "width".into(),
                        value: "100%".into(),
                    },
                    StyleProp {
                        name: "flex-grow".into(),
                        value: "1".into(),
                    },
                ],
                transitions: vec![],
                states: vec![],
            }],
        };
        let l = layout(
            "Composer",
            node_with(
                "Row",
                vec![],
                vec![
                    if_node(
                        LayoutPropValue::SlotRef("outer".into()),
                        vec![
                            text_node("Task"),
                            if_node(LayoutPropValue::SlotRef("inner".into()), vec![input()]),
                            else_node(vec![input()]),
                        ],
                    ),
                    else_node(vec![text_node("Unavailable")]),
                ],
            ),
        );

        let out = from_pipeline(&m, &l, &style)
            .expect("emit nested conditional")
            .output;
        assert!(out.contains("Column(children: ["), "got:\n{out}");
        assert!(
            out.contains("Flexible(child: (_mosaicTruthy(outer)) ?"),
            "the intermediate Column must receive a finite Row width:\n{out}"
        );
        assert_eq!(out.matches("TextField(").count(), 2, "got:\n{out}");
        assert!(
            !out.contains("Expanded("),
            "nested branch inputs must use the intermediate Column context:\n{out}"
        );
    }

    /// A `max-width` cap is a bound the emitter itself is about to write
    /// into the output, so it must survive the direct-Row-child reset.
    ///
    /// The reset is right for an *inherited* flag: a direct Row child
    /// really is unbounded in the general case, which is what
    /// `nested_if_inside_row_branch_column_resets_direct_row_context`
    /// protects. An explicit cap is different in kind -- the
    /// `ConstrainedBox` that bounds the subtree is emitted a few lines
    /// later, unconditionally.
    ///
    /// Placing the capped node as a direct Row child is the whole point of
    /// the fixture: under the root the subtree is already bounded and the
    /// cap would be indistinguishable from doing nothing. That is exactly
    /// how the first attempt at this (a threaded `width_bounded` flag,
    /// dropped in #14901) passed every product-level check while changing
    /// no output at all.
    #[test]
    fn a_max_width_cap_bounds_its_subtree_through_the_row_child_reset() {
        let m = component("Capped", vec![slot("label", SlotType::Text, false)], vec![]);
        let style = StyleDef {
            component_name: "Capped".into(),
            parts: vec![PartStyle {
                name: "cap".into(),
                base: vec![StyleProp {
                    name: "max-width".into(),
                    value: "760px".into(),
                }],
                transitions: vec![],
                states: vec![],
            }],
        };
        let mut capped = node_with(
            "Box",
            vec![],
            vec![node_with(
                "Row",
                vec![],
                vec![text_node("some long cell text"), text_node("and more")],
            )],
        );
        capped.part_name = Some("cap".into());
        let l = layout("Capped", node_with("Row", vec![], vec![capped]));
        let out = from_pipeline(&m, &l, &style).expect("emit").output;

        assert!(out.contains("maxWidth: 760"), "cap must be emitted:\n{out}");
        // Count rather than match a rendered line: the emitter pads between
        // `child:` and the child, so a literal match would be asserting the
        // indentation instead of the behaviour.
        assert_eq!(
            out.matches("Flexible(child:").count(),
            2,
            "the Row under the cap is bounded, so both Text children can \
             shrink:\n{out}"
        );
    }

    /// A conditional whose branch is a single `Text` is the shape the
    /// original rule missed: `children.len() > 1` is false, so the
    /// `Flexible` never landed and the `Text` measured at its natural
    /// width. TaskApp's task row is five of these side by side, which is
    /// what made it overflow.
    #[test]
    fn single_text_if_as_direct_row_child_emits_flexible() {
        let m = component("Row1", vec![slot("shown", SlotType::Bool, true)], vec![]);
        let style = StyleDef {
            component_name: "Row1".into(),
            parts: vec![],
        };
        let l = layout(
            "Row1",
            node_with(
                "Row",
                vec![],
                vec![if_node(
                    LayoutPropValue::SlotRef("shown".into()),
                    vec![text_node("A very long piece of cell text")],
                )],
            ),
        );
        let out = from_pipeline(&m, &l, &style).expect("emit").output;
        assert!(
            out.contains("Flexible(child: (_mosaicTruthy(shown)) ?"),
            "a single-Text conditional must be able to give width back:\n{out}"
        );
        // The absent else is already zero-width, so it neither needs nor is
        // harmed by the wrap -- but it must still be the wrapped ternary's
        // else, not a second flex child competing for the same space.
        assert_eq!(out.matches("Flexible(").count(), 1, "got:\n{out}");
    }

    /// The other direction: a branch that cannot shrink is left alone.
    /// Being wrong here would hand a fixed-size widget a loose constraint
    /// it never asked for.
    #[test]
    fn single_icon_if_as_direct_row_child_does_not_emit_flexible() {
        let m = component("Row2", vec![slot("shown", SlotType::Bool, true)], vec![]);
        let style = StyleDef {
            component_name: "Row2".into(),
            parts: vec![],
        };
        let l = layout(
            "Row2",
            node_with(
                "Row",
                vec![],
                vec![if_node(
                    LayoutPropValue::SlotRef("shown".into()),
                    vec![LayoutNode {
                        tag: "Icon".into(),
                        part_name: None,
                        props: vec![LayoutProp {
                            name: "glyph".into(),
                            value: LayoutPropValue::String("check".into()),
                        }],
                        children: vec![],
                    }],
                )],
            ),
        );
        let out = from_pipeline(&m, &l, &style).expect("emit").output;
        assert!(
            !out.contains("Flexible("),
            "a fixed-size branch must not be wrapped:\n{out}"
        );
    }

    /// A nested Row is shrink-wrapped by its parent Row. Even a loose
    /// `Flexible` is invalid in that unbounded-width context, so a
    /// multi-widget conditional inside it must remain a non-flex child.
    #[test]
    fn multi_widget_if_inside_nested_row_does_not_emit_flexible() {
        let m = component(
            "Toolbar",
            vec![slot("active", SlotType::Bool, true)],
            vec![],
        );
        let l = layout(
            "Toolbar",
            node_with(
                "Row",
                vec![],
                vec![node_with(
                    "Row",
                    vec![],
                    vec![
                        if_node(
                            LayoutPropValue::SlotRef("active".into()),
                            vec![text_node("List"), text_node("Board")],
                        ),
                        else_node(vec![text_node("Timeline"), text_node("Notes")]),
                    ],
                )],
            ),
        );

        let out = from_pipeline(&m, &l, &empty_style("Toolbar"))
            .expect("emit nested row conditional")
            .output;
        assert!(out.contains("Column(children: ["), "got:\n{out}");
        assert!(
            !out.contains("Flexible(child:"),
            "a shrink-wrapped nested Row cannot host flex children:\n{out}"
        );
    }

    /// `If ( when: <expr> ) { Text("yes") }`, for #15464.
    fn dollar_if_tree(when: &str) -> LayoutNode {
        if_node(
            LayoutPropValue::Expr(when.to_string()),
            vec![text_node("yes")],
        )
    }

    // ----- #15464: `$` in an Expr string literal is not interpolation -----

    #[test]
    fn expr_string_dollar_scanner_escapes_only_inside_strings() {
        let cases = [
            (r#"( x == "${boom()}" )"#, r#"( x == "\${boom()}" )"#),
            (r#"( x == "$y" )"#, r#"( x == "\$y" )"#),
            // An author's backslash arrives as `\\`; the `$` after it is bare.
            (r#"x == "a\\$b""#, r#"x == "a\\\$b""#),
            // Already escaped: left alone, not double-escaped.
            (r#"x == "\$b""#, r#"x == "\$b""#),
            // An escaped quote does not end the string.
            (r#"x == "\"$b""#, r#"x == "\"\$b""#),
            // Two strings, with code between them.
            (r#""$a" == "$b""#, r#""\$a" == "\$b""#),
            // Single-quoted strings are tracked too.
            (r#"a == 'q$'"#, r#"a == 'q\$'"#),
            // Positive control: outside a string, byte for byte.
            ("a$b == c", "a$b == c"),
            (r#"( a == "x" ) && b$ != c"#, r#"( a == "x" ) && b$ != c"#),
        ];
        for (input, want) in cases {
            assert_eq!(escape_interpolation_in_expr(input), want, "input: {input}");
        }
    }

    #[test]
    fn expr_string_literal_dollar_is_not_interpolated() {
        let when = r#"( x == "${boom()}" || x == "$y" )"#;
        let l = layout("X", dollar_if_tree(when));
        let m = component("X", vec![], vec![]);
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            out.contains(r#"( x == "\${boom()}" || x == "\$y" )"#),
            "expected both dollars escaped, got:\n{out}"
        );
        assert!(
            !out.contains(r#"== "${boom"#),
            "live ${{...}} template:\n{out}"
        );
        assert!(!out.contains(r#"== "$y""#), "live $name template:\n{out}");
    }

    #[test]
    fn expr_without_string_dollar_is_emitted_unchanged() {
        let when = r#"( status == "done" && count >= 2 )"#;
        let l = layout("X", dollar_if_tree(when));
        assert_eq!(layout_with_escaped_expr_strings(&l), l);
        let m = component("X", vec![], vec![]);
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            out.contains(when),
            "expected the Expr verbatim, got:\n{out}"
        );
    }

    // ----- If when: is an Expr — passes through verbatim --------------------

    #[test]
    fn if_with_expr_when_passes_through_expression_text() {
        // If ( when: <expr 'cellRow == editRow && cellCol == editCol'> )
        // This is the Cell.mll predicate shape — verifies the Cell case
        // works after this PR even without UI29 §3.4 (since the names
        // resolve to Cell's own slots).
        let m = component(
            "X",
            vec![
                slot("cellRow", SlotType::Number, true),
                slot("editRow", SlotType::Number, true),
                slot("cellCol", SlotType::Number, true),
                slot("editCol", SlotType::Number, true),
            ],
            vec![],
        );
        let l = layout(
            "X",
            if_node(
                LayoutPropValue::Expr("cellRow == editRow && cellCol == editCol".into()),
                vec![text_node("editing")],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).expect("ok");
        assert!(
            r.output
                .contains("((_mosaicTruthy(cellRow == editRow && cellCol == editCol)) ?"),
            "expected the Expr source threaded into the ternary, got:\n{}",
            r.output
        );
    }

    // ----- Empty For body — yields a SizedBox.shrink in the closure -------

    #[test]
    fn for_with_empty_body_emits_sizedbox_shrink_in_closure() {
        let m = component("X", vec![slot("rows", SlotType::Text, true)], vec![]);
        let l = layout(
            "X",
            for_node(LayoutPropValue::SlotRef("rows".into()), "r", None, vec![]),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).expect("ok");
        assert!(
            r.output
                .contains("Column(children: rows.map((_) => const SizedBox.shrink())"),
            "expected SizedBox.shrink() body for empty For, got:\n{}",
            r.output
        );
    }

    // ----- Nested For (Grid.mll shape) compiles end-to-end ----------------
    //
    // This is the v0.2.0 Grid composition: outer For over rows,
    // inner For over a hardcoded Expr (we can't reference outer
    // bindings until UI29 §3.4 lands). The Expr-as-each form
    // sidesteps §3.4 — useful as a sanity check that the inner
    // emit_for_dart recursion works.

    // ── X5 Flutter analog: semantic-glyph lowering ──────────────

    /// `Icon (glyph: "spinner")` lowers to
    /// `CircularProgressIndicator()` — Material's `Icons.spinner`
    /// doesn't exist (would compile to `Icons.star` via the
    /// `unwrap_or("star")` default, which is the wrong visual
    /// semantic for a spinner).  The semantic table fires before
    /// the `Icons.<name>` path.
    #[test]
    fn x5_icon_with_glyph_spinner_lowers_to_circular_progress_indicator() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "Icon",
                vec![LayoutProp {
                    name: "glyph".to_string(),
                    value: LayoutPropValue::String("spinner".to_string()),
                }],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).expect("ok");
        let out = &r.output;
        assert!(
            out.contains("CircularProgressIndicator()"),
            "expected CircularProgressIndicator for `spinner`, got:\n{out}"
        );
        assert!(
            !out.contains("Icons.spinner"),
            "Icons.spinner doesn't exist in Material — must NOT appear, got:\n{out}"
        );
        assert!(
            !out.contains("Icons.star"),
            "default fallback Icons.star must NOT fire when semantic match succeeds, got:\n{out}"
        );
    }

    /// X5 Flutter analog: `source` prop also flows through the
    /// semantic table.  `Icon (source: "spinner")` is the same
    /// declaration in mosaic-pkg-toolkit's idiom for emitters that
    /// historically expected `source` instead of `glyph`.
    #[test]
    fn x5_icon_with_source_spinner_also_lowers_to_circular_progress_indicator() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "Icon",
                vec![LayoutProp {
                    name: "source".to_string(),
                    value: LayoutPropValue::String("spinner".to_string()),
                }],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).expect("ok");
        assert!(
            r.output.contains("CircularProgressIndicator()"),
            "got:\n{}",
            r.output
        );
    }

    /// X5 scope: non-semantic glyph names still lower to
    /// `Icon(Icons.<name>)`.  `Save`, `home`, `settings` all stay
    /// on the FontIcon-equivalent (Icons.x) path.
    #[test]
    fn x5_icon_with_non_semantic_glyph_still_emits_icons_dot_name() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "Icon",
                vec![LayoutProp {
                    name: "glyph".to_string(),
                    value: LayoutPropValue::String("home".to_string()),
                }],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).expect("ok");
        assert!(
            r.output.contains("Icon(Icons.home)"),
            "non-semantic glyph must lower to Icons.<name>, got:\n{}",
            r.output
        );
    }

    /// X5 Flutter analog: prop-name compatibility — the toolkit's
    /// preferred `glyph` name flows through the legacy `source`
    /// path so the same `.mll` source renders correctly on both
    /// XAML and Flutter.
    #[test]
    fn icon_glyph_prop_is_accepted_as_synonym_for_source() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "Icon",
                vec![LayoutProp {
                    name: "glyph".to_string(),
                    value: LayoutPropValue::String("settings".to_string()),
                }],
                vec![],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).expect("ok");
        assert!(
            r.output.contains("Icon(Icons.settings)"),
            "glyph prop must be accepted as a synonym for source, got:\n{}",
            r.output
        );
    }

    #[test]
    fn nested_for_inside_row_compiles_with_expr_inner_each() {
        let m = component("X", vec![slot("rows", SlotType::Text, true)], vec![]);
        let l = layout(
            "X",
            for_node(
                LayoutPropValue::SlotRef("rows".into()),
                "row",
                Some("r"),
                vec![node_with(
                    "Row",
                    vec![],
                    vec![for_node(
                        // §3.4 placeholder: pretend `row` is an Expr.
                        // The real fix lands when scoping enables NAME refs.
                        LayoutPropValue::Expr("row".into()),
                        "cell",
                        Some("c"),
                        vec![text_node("cell")],
                    )],
                )],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).expect("ok");
        let out = &r.output;
        // Outer For shape.
        assert!(out.contains("rows.asMap().entries.map((entry)"));
        assert!(out.contains("final r = entry.key;"));
        assert!(out.contains("final row = entry.value;"));
        // Inner For shape — uses the Expr text 'row' as the collection.
        assert!(out.contains("...row.map((cell)"));
        assert!(!out.contains("final c = entry.key;"));
    }

    // ====================================================================
    // Spreadsheet-grid lowering (Bug A: For-spread; Bug B: cell styling)
    // ====================================================================

    /// A `Box` carrying a `part_name`, so the styled-cell path fires.
    fn box_part(part: &str, props: Vec<LayoutProp>, children: Vec<LayoutNode>) -> LayoutNode {
        LayoutNode {
            tag: "Box".into(),
            part_name: Some(part.to_string()),
            props,
            children,
        }
    }

    /// `state-when-<state>: ( expr )` prop on a Box, matching the
    /// post-resolution Cell.mll shape.
    fn state_when(state: &str, expr: &str) -> LayoutProp {
        LayoutProp {
            name: format!("state-when-{state}"),
            value: LayoutPropValue::Expr(expr.into()),
        }
    }

    /// The Grid.dark.msl `cell` part (border + padding + height +
    /// right-align + selected/editing state blocks) as a StyleDef.
    fn grid_cell_style() -> StyleDef {
        StyleDef {
            component_name: "Grid".into(),
            parts: vec![
                PartStyle {
                    name: "cell".into(),
                    base: vec![
                        StyleProp {
                            name: "border-width".into(),
                            value: "1px".into(),
                        },
                        StyleProp {
                            name: "border-color".into(),
                            value: "#3f3f46".into(),
                        },
                        StyleProp {
                            name: "padding".into(),
                            value: "2px".into(),
                        },
                        StyleProp {
                            name: "height".into(),
                            value: "22px".into(),
                        },
                        StyleProp {
                            name: "text-align".into(),
                            value: "right".into(),
                        },
                    ],
                    transitions: vec![],
                    states: vec![
                        mosstyle_compiler::StateStyle {
                            slot: None,
                            slot_is_bool: false,
                            state: "selected".into(),
                            transitions: vec![],
                            props: vec![
                                StyleProp {
                                    name: "background".into(),
                                    value: "#264f78".into(),
                                },
                                StyleProp {
                                    name: "color".into(),
                                    value: "#ffffff".into(),
                                },
                            ],
                        },
                        mosstyle_compiler::StateStyle {
                            slot: None,
                            slot_is_bool: false,
                            state: "editing".into(),
                            transitions: vec![],
                            props: vec![StyleProp {
                                name: "background".into(),
                                value: "#1f4f3f".into(),
                            }],
                        },
                    ],
                },
                PartStyle {
                    name: "header-cell".into(),
                    base: vec![
                        StyleProp {
                            name: "background".into(),
                            value: "#2d2d30".into(),
                        },
                        StyleProp {
                            name: "color".into(),
                            value: "#9d9d9d".into(),
                        },
                        StyleProp {
                            name: "text-align".into(),
                            value: "center".into(),
                        },
                        StyleProp {
                            name: "border-width".into(),
                            value: "1px".into(),
                        },
                        StyleProp {
                            name: "border-color".into(),
                            value: "#3f3f46".into(),
                        },
                    ],
                    transitions: vec![],
                    states: vec![],
                },
            ],
        }
    }

    // ----- Bug A: a For inside a Row SPREADS its cells (no Column) ----------

    #[test]
    fn for_inside_row_spreads_into_parent_children_no_nested_column() {
        // Row { For ( each: slot: cells , as: v , index: c ) { Text(( v )) } }
        // The header / data-row shape. The For must SPREAD with `...` so
        // the Row lays the cells out HORIZONTALLY; a nested `Column`
        // (the old bug) would stack them vertically.
        let m = component("X", vec![slot("cells", SlotType::Text, true)], vec![]);
        let inner_for = for_node(
            LayoutPropValue::SlotRef("cells".into()),
            "v",
            Some("c"),
            vec![text_node("x")],
        );
        let l = layout("X", node_with("Row", vec![], vec![inner_for]));
        let r = from_pipeline(&m, &l, &empty_style("X")).expect("ok");
        let out = &r.output;
        // The For lowered to a collection spread directly in the Row.
        assert!(
            out.contains("...cells.map((_)"),
            "expected a spread with an anonymous unused item binding, got:\n{out}"
        );
        // The Row owns the cells; the For must NOT wrap them in its own
        // Column (that was the vertical-stack bug).
        assert!(
            !out.contains("Column(children: cells"),
            "For inside a Row must NOT nest a Column, got:\n{out}"
        );
        assert!(
            out.contains("Row("),
            "expected the enclosing Row, got:\n{out}"
        );
    }

    // ----- A top-level For keeps the standalone Column fallback ------------

    #[test]
    fn for_at_root_keeps_standalone_column_fallback() {
        // A `For` that is NOT a direct child of a Row/Column children-list
        // (here it's the layout root) keeps the self-contained
        // `Column(children: …map().toList())` form.
        let m = component("X", vec![slot("rows", SlotType::Text, true)], vec![]);
        let l = layout(
            "X",
            for_node(
                LayoutPropValue::SlotRef("rows".into()),
                "row",
                Some("r"),
                vec![text_node("x")],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).expect("ok");
        let out = &r.output;
        assert!(
            out.contains("Column(children: rows.asMap().entries.map((entry)"),
            "root For must keep the standalone Column form, got:\n{out}"
        );
        assert!(
            out.contains(".toList())"),
            "standalone form ends in `.toList())`, got:\n{out}"
        );
        assert!(
            !out.contains("final row = entry.value;"),
            "unused authored item bindings must not become analyzer warnings:\n{out}"
        );
        assert!(
            !out.trim_start().starts_with("...") && !out.contains("return\n      ...rows"),
            "root For must not be a bare spread, got:\n{out}"
        );
    }

    // ----- Bug B: cell Container has decoration.border / width / alignment --

    #[test]
    fn styled_cell_box_emits_decorated_container() {
        // Row { For ( each: slot: cells , index: c ) {
        //   Box [cell] ( state-when-selected, state-when-editing ) {
        //     If (when: slot: is-editing) { HostInput } Else { Text }
        //   }
        // } }  inside a HostTable that carries the columnWidths colgroup.
        let m = component(
            "Grid",
            vec![
                slot("cells", SlotType::Text, true),
                slot(
                    "column-widths",
                    SlotType::List(Box::new(ListInnerType::Number)),
                    true,
                ),
                slot("is-editing", SlotType::Bool, true),
            ],
            vec![],
        );

        let cell = box_part(
            "cell",
            vec![
                state_when("selected", "( r == selectedRow && c == selectedCol )"),
                state_when("editing", "( r == editRow && c == editCol )"),
            ],
            vec![
                if_node(
                    LayoutPropValue::SlotRef("is-editing".into()),
                    vec![text_node("e")],
                ),
                else_node(vec![text_node("d")]),
            ],
        );
        let row = node_with(
            "Row",
            vec![],
            vec![for_node(
                LayoutPropValue::SlotRef("cells".into()),
                "v",
                Some("c"),
                vec![cell],
            )],
        );
        // colgroup so columnWidths threading fires.
        let colgroup = node_with(
            "HostTableColGroup",
            vec![],
            vec![for_node(
                LayoutPropValue::SlotRef("column-widths".into()),
                "w",
                Some("cw"),
                vec![node("Col")],
            )],
        );
        let table = node_with("HostTable", vec![], vec![colgroup, row]);
        let l = layout("Grid", table);

        let r = from_pipeline(&m, &l, &grid_cell_style()).expect("ok");
        let out = &r.output;

        // Border, width, height, alignment present on the cell Container.
        assert!(
            out.contains("border: Border.all(color: const Color(0xFF3F3F46), width: 1)"),
            "cell must draw the 1px #3f3f46 border, got:\n{out}"
        );
        assert!(
            out.contains("width: columnWidths[c]"),
            "cell width must index the columnWidths slot by the For index, got:\n{out}"
        );
        assert!(
            out.contains("height: 22"),
            "cell height must be 22, got:\n{out}"
        );
        assert!(
            out.contains("alignment: Alignment.centerRight"),
            "text-align:right must lower to Alignment.centerRight, got:\n{out}"
        );
        // Background rides inside the decoration (NOT a Container `color:`
        // alongside `decoration:` — that's a Flutter assertion failure).
        assert!(
            out.contains("decoration: BoxDecoration(color:"),
            "background must live inside BoxDecoration, got:\n{out}"
        );
        assert!(
            !out.contains("Container(\n")
                || !out.contains(", color: const Color")
                || out.contains("decoration: BoxDecoration"),
            "a Container must not carry both color: and decoration:, got:\n{out}"
        );
        // Selected → blue fill + white text; editing → green fill.
        assert!(
            out.contains("? const Color(0xFF264F78)"),
            "selected state must fill #264f78, got:\n{out}"
        );
        assert!(
            out.contains("? const Color(0xFF1F4F3F)"),
            "editing state must fill #1f4f3f, got:\n{out}"
        );
        assert!(
            out.contains("? const Color(0xFFFFFFFF)"),
            "selected state must whiten text, got:\n{out}"
        );
        // The state predicate text threads through verbatim.
        assert!(
            out.contains("r == selectedRow && c == selectedCol"),
            "selected predicate must reach the generated Dart, got:\n{out}"
        );
    }

    // ----- Bug B: header cell background is #2d2d30, not the text color ----

    #[test]
    fn header_cell_background_is_panel_color_not_text_color() {
        // Row { For ( each: slot: headers , index: ch ) {
        //   Box [header-cell] { Text(( h )) }
        // } }
        let m = component("Grid", vec![slot("headers", SlotType::Text, true)], vec![]);
        let header = box_part("header-cell", vec![], vec![text_node("A")]);
        let row = node_with(
            "Row",
            vec![],
            vec![for_node(
                LayoutPropValue::SlotRef("headers".into()),
                "h",
                Some("ch"),
                vec![header],
            )],
        );
        let l = layout("Grid", node_with("HostTableHead", vec![], vec![row]));

        let r = from_pipeline(&m, &l, &grid_cell_style()).expect("ok");
        let out = &r.output;

        // The Container BACKGROUND must be the panel color #2d2d30 …
        assert!(
            out.contains("decoration: BoxDecoration(color: const Color(0xFF2D2D30)"),
            "header background must be #2d2d30 inside the decoration, got:\n{out}"
        );
        // … and the TEXT color #9d9d9d must land on the child Text style,
        // NOT on the Container background (the original bug).
        assert!(
            out.contains("color: const Color(0xFF9D9D9D)"),
            "header text color #9d9d9d must reach the TextStyle, got:\n{out}"
        );
        assert!(
            !out.contains("color: const Color(0xFF9D9D9D), border"),
            "the #9d9d9d TEXT color must not be used as the box background, got:\n{out}"
        );
        // Header is center-aligned.
        assert!(
            out.contains("alignment: Alignment.center"),
            "header text-align:center must lower to Alignment.center, got:\n{out}"
        );
    }

    // ---------------------------------------------------------------------
    // #13010 — HostDialog: a real dialog route, not a placeholder
    // ---------------------------------------------------------------------

    /// A `HostDialog` with `open: slot: x`, a literal `title`, an
    /// `onClose` emit, and a single child lowers to a real
    /// `_MosaicDialogHost` + `AlertDialog`, not the old placeholder.
    #[test]
    fn host_dialog_with_open_slot_emits_real_dialog_host() {
        let m = component(
            "Modal",
            vec![slot("open", SlotType::Bool, true)],
            vec![emit("onClose", vec![])],
        );
        let l = layout(
            "Modal",
            node_with(
                "HostDialog",
                vec![
                    LayoutProp {
                        name: "open".into(),
                        value: LayoutPropValue::SlotRef("open".into()),
                    },
                    LayoutProp {
                        name: "title".into(),
                        value: LayoutPropValue::String("Save changes?".into()),
                    },
                    LayoutProp {
                        name: "onClose".into(),
                        value: LayoutPropValue::EmitRef("onClose".into()),
                    },
                ],
                vec![node_with(
                    "Text",
                    vec![LayoutProp {
                        name: "content".into(),
                        value: LayoutPropValue::String("Body".into()),
                    }],
                    vec![],
                )],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Modal")).unwrap().output;
        assert!(
            !out.contains("TODO: HostDialog"),
            "expected a real dialog, not the placeholder, got:\n{out}"
        );
        assert!(
            out.contains("_MosaicDialogHost("),
            "expected the shared dialog host widget, got:\n{out}"
        );
        assert!(
            out.contains("open: open,"),
            "expected the open slot's live value, got:\n{out}"
        );
        assert!(
            out.contains("onClose: () { dispatch(const ModalEventClose()); },"),
            "expected the onClose dispatch closure, got:\n{out}"
        );
        assert!(
            out.contains("title: Text(\"Save changes?\"),"),
            "expected the literal title, got:\n{out}"
        );
        assert!(
            out.contains("content:") && out.contains("Text(\"Body\")"),
            "expected the single child as content, got:\n{out}"
        );
        assert!(
            out.contains("class _MosaicDialogHost extends StatefulWidget"),
            "expected the shared dialog helper class to be emitted, got:\n{out}"
        );
    }

    /// UI29-1 §3.3: the dialog is a `DialogRoute` this host pushes and
    /// removes itself, never `showDialog`/`showRawDialog`, whose desktop
    /// windowing path aborts macOS AOT builds of any app carrying it.
    #[test]
    fn host_dialog_pushes_its_own_route_and_never_calls_show_dialog() {
        let helper = emit_dialog_helper();
        for call in [
            "showDialog",
            "showRawDialog",
            "showGeneralDialog",
            "maybePop",
        ] {
            assert!(
                !helper.contains(call),
                "the dialog helper calls {call}:\n{helper}"
            );
        }
        let required = [
            // A route of its own, on the root navigator, as showDialog uses.
            "final route = DialogRoute<void>(",
            "Navigator.of(context, rootNavigator: true)\n        .push<void>(route)",
            // What showDialog would have given the route.
            "DialogTheme.of(context).barrierColor ??",
            "traversalEdgeBehavior: TraversalEdgeBehavior.closedLoop,",
            "barrierDismissible: widget.barrierDismissible,",
            // One route per open, however many rebuilds ask before the frame.
            "if (!mounted || !widget.open || _route != null) return;",
            // A host-driven close runs after the frame and removes this
            // route, never one pushed above it.
            "WidgetsBinding.instance.addPostFrameCallback((_) => _close());",
            "if (route.isCurrent) {\n      route.navigator!.pop();",
            "route.navigator!.removeRoute(route);",
            // onClose once per open, never for a component that is gone,
            // which takes its dialog with it.
            "if (!identical(_route, route)) return;",
            "if (mounted) widget.onClose?.call();",
            "void dispose() {",
        ];
        for needle in required {
            assert!(helper.contains(needle), "missing {needle:?}:\n{helper}");
        }
    }

    /// `dismiss-on-backdrop: false` maps to `barrierDismissible: false`.
    /// Unset (the default) emits no attribute at all, relying on
    /// Flutter's own `true` default.
    #[test]
    fn host_dialog_dismiss_on_backdrop_false_sets_barrier_dismissible_false() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "HostDialog",
                vec![LayoutProp {
                    name: "dismiss-on-backdrop".into(),
                    value: LayoutPropValue::Keyword("false".into()),
                }],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            out.contains("barrierDismissible: false,"),
            "expected barrierDismissible: false, got:\n{out}"
        );
    }

    #[test]
    fn host_dialog_default_dismiss_on_backdrop_emits_no_barrier_attr() {
        let m = component("X", vec![], vec![]);
        let l = layout("X", node_with("HostDialog", vec![], vec![]));
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        // The shared helper class itself always mentions
        // `barrierDismissible` (it's a field/parameter there) --
        // check the *call site* doesn't pass one, not that the word
        // never appears anywhere in the file.
        assert!(
            !out.contains("barrierDismissible: false"),
            "expected no barrierDismissible: false at the call site when unset, got:\n{out}"
        );
    }

    /// Multiple children are wrapped in a `Column` (via the paired
    /// walker, matching `emit_host_scroll`'s identical shape) rather
    /// than only the first child surviving.
    #[test]
    fn host_dialog_multiple_children_wrapped_in_column() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "HostDialog",
                vec![],
                vec![
                    node_with(
                        "Text",
                        vec![LayoutProp {
                            name: "content".into(),
                            value: LayoutPropValue::String("One".into()),
                        }],
                        vec![],
                    ),
                    node_with(
                        "Text",
                        vec![LayoutProp {
                            name: "content".into(),
                            value: LayoutPropValue::String("Two".into()),
                        }],
                        vec![],
                    ),
                ],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            out.contains("content: Column("),
            "expected multiple children wrapped in a Column, got:\n{out}"
        );
        assert!(out.contains("\"One\""), "expected first child, got:\n{out}");
        assert!(
            out.contains("\"Two\""),
            "expected second child, got:\n{out}"
        );
    }

    /// #13010's documented scope decision: `modal: false` is NOT
    /// implemented (a Flutter dialog route is inherently modal) --
    /// it must keep the old placeholder rather than emit a
    /// wrong-shaped (still-modal) dialog silently.
    #[test]
    fn host_dialog_modal_false_keeps_placeholder() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "HostDialog",
                vec![LayoutProp {
                    name: "modal".into(),
                    value: LayoutPropValue::Keyword("false".into()),
                }],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            out.contains("SizedBox.shrink()"),
            "expected the placeholder for modal:false, got:\n{out}"
        );
        assert!(
            !out.contains("_MosaicDialogHost("),
            "modal:false must not emit the real dialog host, got:\n{out}"
        );
        assert!(
            !out.contains("class _MosaicDialogHost"),
            "the shared helper class must not be emitted when no HostDialog uses it, got:\n{out}"
        );
    }

    /// The shared `_MosaicDialogHost` helper class is emitted exactly
    /// once even with multiple `HostDialog` nodes in the same file,
    /// and not at all when no `HostDialog` is present (matches the
    /// existing `uses_drag`-style gating pattern).
    #[test]
    fn host_dialog_helper_emitted_once_when_used_not_at_all_otherwise() {
        let m = component("X", vec![slot("open", SlotType::Bool, true)], vec![]);
        let l = layout(
            "X",
            node_with(
                "Column",
                vec![],
                vec![
                    node_with(
                        "HostDialog",
                        vec![LayoutProp {
                            name: "open".into(),
                            value: LayoutPropValue::SlotRef("open".into()),
                        }],
                        vec![],
                    ),
                    node_with(
                        "HostDialog",
                        vec![LayoutProp {
                            name: "open".into(),
                            value: LayoutPropValue::SlotRef("open".into()),
                        }],
                        vec![],
                    ),
                ],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        let helper_count = out
            .matches("class _MosaicDialogHost extends StatefulWidget")
            .count();
        assert_eq!(
            helper_count, 1,
            "expected the shared helper class exactly once, got {helper_count}:\n{out}"
        );

        let m2 = component("Y", vec![], vec![]);
        let l2 = layout("Y", node_with("Box", vec![], vec![]));
        let out2 = from_pipeline(&m2, &l2, &empty_style("Y")).unwrap().output;
        assert!(
            !out2.contains("_MosaicDialogHost"),
            "a layout with no HostDialog must not pay for the helper, got:\n{out2}"
        );
    }

    // ====================================================================
    // UI39 — `Path` drawing primitive (#12028 item 3)
    // ====================================================================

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
            tag: "Path".into(),
            part_name: Some(part.to_string()),
            props,
            children: Vec::new(),
        }
    }

    fn style_with_part(component: &str, part: &str, props: Vec<StyleProp>) -> StyleDef {
        StyleDef {
            component_name: component.to_string(),
            parts: vec![PartStyle {
                name: part.to_string(),
                base: props,
                transitions: vec![],
                states: vec![],
            }],
        }
    }

    fn flex_node_with_part(tag: &str, part: &str, children: Vec<LayoutNode>) -> LayoutNode {
        LayoutNode {
            tag: tag.to_string(),
            part_name: Some(part.to_string()),
            props: Vec::new(),
            children,
        }
    }

    #[test]
    fn a_shared_part_is_dropped_when_any_node_occurrence_does_not_consume_it() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "Column",
                vec![],
                vec![
                    flex_node_with_part("Box", "shared", vec![]),
                    flex_node_with_part("Text", "shared", vec![]),
                ],
            ),
        );
        let s = style_with_part(
            "X",
            "shared",
            vec![StyleProp {
                name: "background-color".into(),
                value: "#ff0000".into(),
            }],
        );

        let drops = dropped_style_properties(&m, &l, &s);
        assert_eq!(drops.len(), 1, "got: {drops:?}");
        assert_eq!(drops[0].part, "shared");
        assert_eq!(drops[0].name, "background-color");
    }

    // ====================================================================
    // #15285 -- Text parts keep their authored Flutter typography
    // ====================================================================

    #[test]
    fn text_part_colour_size_and_weight_reach_text_style() {
        let m = component("X", vec![], vec![]);
        let l = layout("X", flex_node_with_part("Text", "label", vec![]));
        let s = style_with_part(
            "X",
            "label",
            vec![
                StyleProp {
                    name: "color".into(),
                    value: "#e3eee4".into(),
                },
                StyleProp {
                    name: "font-size".into(),
                    value: "13px".into(),
                },
                StyleProp {
                    name: "font-weight".into(),
                    value: "600".into(),
                },
            ],
        );

        let out = from_pipeline(&m, &l, &s).expect("ok").output;
        assert!(
            out.contains(
                "Text(\"\", style: TextStyle(color: const Color(0xFFE3EEE4), fontSize: 13, fontWeight: FontWeight.w600))"
            ),
            "authored Text-part typography must reach TextStyle, got:\n{out}"
        );

        let drops = dropped_style_properties(&m, &l, &s);
        assert!(
            drops.is_empty(),
            "implemented typography was reported dropped: {drops:?}"
        );
    }

    #[test]
    fn text_transform_uppercase_rewrites_display_content_and_unknown_values_drop() {
        let m = component("X", vec![], vec![]);
        let mut text = flex_node_with_part("Text", "label", vec![]);
        text.props.push(LayoutProp {
            name: "content".into(),
            value: LayoutPropValue::String("Task label".into()),
        });
        let l = layout("X", text);
        let s = style_with_part(
            "X",
            "label",
            vec![StyleProp {
                name: "text-transform".into(),
                value: "uppercase".into(),
            }],
        );

        let out = from_pipeline(&m, &l, &s).expect("ok").output;
        assert!(out.contains("Text((\"Task label\").toUpperCase())"), "{out}");
        assert!(dropped_style_properties(&m, &l, &s).is_empty());

        let unsupported = style_with_part(
            "X",
            "label",
            vec![StyleProp {
                name: "text-transform".into(),
                value: "capitalize".into(),
            }],
        );
        let drops = dropped_style_properties(&m, &l, &unsupported);
        assert_eq!(drops.len(), 1, "got: {drops:?}");
        assert_eq!(drops[0].name, "text-transform");
    }

    // ====================================================================
    // #16241 -- Text parts keep authored directional padding
    // ====================================================================

    #[test]
    fn text_padding_resolves_each_edge_with_longhand_precedence() {
        let m = component("X", vec![], vec![]);
        let l = layout("X", flex_node_with_part("Text", "label", vec![]));
        let s = style_with_part(
            "X",
            "label",
            vec![
                StyleProp {
                    name: "padding".into(),
                    value: "8px".into(),
                },
                StyleProp {
                    name: "padding-left".into(),
                    value: "18px".into(),
                },
                StyleProp {
                    name: "padding-top".into(),
                    value: "6px".into(),
                },
                StyleProp {
                    name: "padding-right".into(),
                    value: "7px".into(),
                },
            ],
        );

        let out = from_pipeline(&m, &l, &s).expect("ok").output;
        assert!(
            out.contains(
                "const Padding(padding: EdgeInsets.fromLTRB(18, 6, 7, 8), child: Text(\"\"))"
            ),
            "directional padding did not wrap the Text widget:\n{out}"
        );
        assert!(
            dropped_style_properties(&m, &l, &s).is_empty(),
            "implemented Text padding was reported dropped"
        );
    }

    #[test]
    fn uniform_text_padding_keeps_compact_insets_inside_semantics() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            LayoutNode {
                tag: "Text".into(),
                part_name: Some("label".into()),
                props: vec![LayoutProp {
                    name: "a11y-role".into(),
                    value: LayoutPropValue::Keyword("heading".into()),
                }],
                children: vec![],
            },
        );
        let s = style_with_part(
            "X",
            "label",
            vec![StyleProp {
                name: "padding".into(),
                value: "4px".into(),
            }],
        );

        let out = from_pipeline(&m, &l, &s).expect("ok").output;
        assert!(
            out.contains(
                "Semantics(header: true, child: const Padding(padding: EdgeInsets.all(4), child: Text(\"\")))"
            ),
            "Semantics must wrap the padded Text widget:\n{out}"
        );
        assert!(
            dropped_style_properties(&m, &l, &s).is_empty(),
            "implemented Text padding was reported dropped"
        );
    }

    #[test]
    fn rounded_text_surface_keeps_its_background_and_radius() {
        let m = component("X", vec![], vec![]);
        let l = layout("X", flex_node_with_part("Text", "chip", vec![]));
        let s = style_with_part(
            "X",
            "chip",
            vec![
                StyleProp {
                    name: "background".into(),
                    value: "#faedd6".into(),
                },
                StyleProp {
                    name: "border-radius".into(),
                    value: "20".into(),
                },
            ],
        );

        let out = from_pipeline(&m, &l, &s).expect("ok").output;
        assert!(
            out.contains(
                "Container(decoration: BoxDecoration(color: const Color(0xFFFAEDD6), borderRadius: BorderRadius.circular(20)), child: const Text(\"\"))"
            ),
            "a rounded text chip needs one painted native surface:\n{out}"
        );
        assert!(dropped_style_properties(&m, &l, &s).is_empty());
    }

    #[test]
    fn unsafe_text_radius_stays_reported_and_never_enters_dart() {
        let m = component("X", vec![], vec![]);
        let l = layout("X", flex_node_with_part("Text", "chip", vec![]));
        let s = style_with_part(
            "X",
            "chip",
            vec![StyleProp {
                name: "border-radius".into(),
                value: "50%".into(),
            }],
        );

        let out = from_pipeline(&m, &l, &s).expect("ok").output;
        assert!(!out.contains("BorderRadius"), "got:\n{out}");
        let drops = dropped_style_properties(&m, &l, &s);
        assert_eq!(drops.len(), 1, "got: {drops:?}");
        assert_eq!(drops[0].name, "border-radius");
    }

    // ====================================================================
    // #16201 -- button and container parts keep authored font sizes
    // ====================================================================

    #[test]
    fn host_button_part_font_size_reaches_its_text_label() {
        let m = component("X", vec![], vec![]);
        let l = layout("X", flex_node_with_part("HostButton", "action", vec![]));
        let s = style_with_part(
            "X",
            "action",
            vec![StyleProp {
                name: "font-size".into(),
                value: "13px".into(),
            }],
        );

        let out = from_pipeline(&m, &l, &s).expect("ok").output;
        assert!(
            out.contains("child: Text(\"\", style: TextStyle(fontSize: 13))"),
            "authored HostButton font size must reach its Text label, got:\n{out}"
        );
        assert!(
            dropped_style_properties(&m, &l, &s).is_empty(),
            "implemented HostButton font size was reported dropped"
        );
    }

    #[test]
    fn container_part_font_size_reaches_descendant_text() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            flex_node_with_part("Row", "pill", vec![text_node("Status")]),
        );
        let s = style_with_part(
            "X",
            "pill",
            vec![StyleProp {
                name: "font-size".into(),
                value: "12".into(),
            }],
        );

        let out = from_pipeline(&m, &l, &s).expect("ok").output;
        assert!(
            out.contains("DefaultTextStyle.merge(style: TextStyle(fontSize: 12), child: Row("),
            "container font size must be inherited by descendant Text widgets, got:\n{out}"
        );
        assert!(
            dropped_style_properties(&m, &l, &s).is_empty(),
            "implemented container font size was reported dropped"
        );
    }

    #[test]
    fn host_button_part_font_weight_reaches_its_text_label() {
        let m = component("X", vec![], vec![]);
        let l = layout("X", flex_node_with_part("HostButton", "action", vec![]));
        let s = style_with_part(
            "X",
            "action",
            vec![StyleProp {
                name: "font-weight".into(),
                value: "bold".into(),
            }],
        );

        let out = from_pipeline(&m, &l, &s).expect("ok").output;
        assert!(
            out.contains("child: Text(\"\", style: TextStyle(fontWeight: FontWeight.w700))"),
            "authored HostButton font weight must reach its Text label, got:\n{out}"
        );
        assert!(
            dropped_style_properties(&m, &l, &s).is_empty(),
            "implemented HostButton font weight was reported dropped"
        );
    }

    #[test]
    fn container_part_normal_font_weight_reaches_descendant_text() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            flex_node_with_part("Row", "pill", vec![text_node("Status")]),
        );
        let s = style_with_part(
            "X",
            "pill",
            vec![StyleProp {
                name: "font-weight".into(),
                value: "normal".into(),
            }],
        );

        let out = from_pipeline(&m, &l, &s).expect("ok").output;
        assert!(
            out.contains(
                "DefaultTextStyle.merge(style: TextStyle(fontWeight: FontWeight.w400), child: Row("
            ),
            "container font weight must be inherited by descendant Text widgets, got:\n{out}"
        );
        assert!(
            dropped_style_properties(&m, &l, &s).is_empty(),
            "implemented container font weight was reported dropped"
        );
    }

    #[test]
    fn unsupported_container_font_weight_remains_dropped() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            flex_node_with_part("Row", "pill", vec![text_node("Status")]),
        );
        let s = style_with_part(
            "X",
            "pill",
            vec![StyleProp {
                name: "font-weight".into(),
                value: "350".into(),
            }],
        );

        let out = from_pipeline(&m, &l, &s).expect("ok").output;
        assert!(
            !out.contains("fontWeight:"),
            "got unsupported weight:\n{out}"
        );
        let drops = dropped_style_properties(&m, &l, &s);
        assert_eq!(drops.len(), 1, "got: {drops:?}");
        assert_eq!(drops[0].name, "font-weight");
    }

    #[test]
    fn invalid_part_font_sizes_remain_dropped_without_zero_size_text() {
        for tag in ["HostButton", "Row"] {
            let m = component("X", vec![], vec![]);
            let l = layout("X", flex_node_with_part(tag, "invalid", vec![]));
            let s = style_with_part(
                "X",
                "invalid",
                vec![StyleProp {
                    name: "font-size".into(),
                    value: "90%".into(),
                }],
            );

            let out = from_pipeline(&m, &l, &s).expect("ok").output;
            assert!(
                !out.contains("fontSize:"),
                "got zero-size text for {tag}:\n{out}"
            );
            let drops = dropped_style_properties(&m, &l, &s);
            assert_eq!(drops.len(), 1, "got: {drops:?}");
            assert_eq!(drops[0].name, "font-size");
        }
    }

    #[test]
    fn host_input_radius_reaches_dart_and_leaves_no_style_drop() {
        let m = component("X", vec![], vec![]);
        let l = layout("X", flex_node_with_part("HostInput", "field", vec![]));
        let s = style_with_part(
            "X",
            "field",
            vec![
                StyleProp {
                    name: "border".into(),
                    value: "1px solid #32463b".into(),
                },
                StyleProp {
                    name: "border-radius".into(),
                    value: "8px".into(),
                },
            ],
        );

        let out = from_pipeline(&m, &l, &s).expect("ok").output;
        assert!(
            out.contains("borderRadius: BorderRadius.circular(8)"),
            "authored HostInput radius must reach OutlineInputBorder, got:\n{out}"
        );
        assert!(
            dropped_style_properties(&m, &l, &s).is_empty(),
            "implemented HostInput radius was reported dropped"
        );
    }

    #[test]
    fn host_input_radius_stays_reported_when_it_cannot_be_lowered() {
        for props in [
            vec![StyleProp {
                name: "border-radius".into(),
                value: "8px".into(),
            }],
            vec![
                StyleProp {
                    name: "border".into(),
                    value: "1px solid #32463b".into(),
                },
                StyleProp {
                    name: "border-radius".into(),
                    value: "50%".into(),
                },
            ],
        ] {
            let m = component("X", vec![], vec![]);
            let l = layout("X", flex_node_with_part("HostInput", "field", vec![]));
            let s = style_with_part("X", "field", props);

            let out = from_pipeline(&m, &l, &s).expect("ok").output;
            assert!(!out.contains("borderRadius:"), "got:\n{out}");
            let drops = dropped_style_properties(&m, &l, &s);
            assert_eq!(
                drops
                    .iter()
                    .map(|drop| drop.name.as_str())
                    .collect::<Vec<_>>(),
                vec!["border-radius"],
                "only the unlowerable radius should remain: {drops:?}"
            );
        }
    }

    #[test]
    fn flex_align_lowers_to_cross_axis_alignment() {
        for (tag, value) in [
            ("Row", "center-vertical"),
            ("Column", "center-horizontal"),
        ] {
            let m = component("X", vec![], vec![]);
            let l = layout(
                "X",
                flex_node_with_part(tag, "items", vec![text_node("one"), text_node("two")]),
            );
            let s = style_with_part(
                "X",
                "items",
                vec![StyleProp {
                    name: "align".into(),
                    value: value.into(),
                }],
            );

            let out = from_pipeline(&m, &l, &s).expect("ok").output;

            assert!(
                out.contains("crossAxisAlignment: CrossAxisAlignment.center"),
                "got:\n{out}"
            );
            assert!(dropped_style_properties(&m, &l, &s).is_empty());
        }
    }

    #[test]
    fn unsupported_flutter_align_value_remains_a_reported_drop() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            flex_node_with_part("Row", "items", vec![text_node("one")]),
        );
        let s = style_with_part(
            "X",
            "items",
            vec![StyleProp {
                name: "align".into(),
                value: "space-between".into(),
            }],
        );

        let out = from_pipeline(&m, &l, &s).expect("ok").output;
        assert!(!out.contains("crossAxisAlignment:"), "got:\n{out}");
        let drops = dropped_style_properties(&m, &l, &s);
        assert_eq!(drops.len(), 1, "got: {drops:?}");
        assert_eq!(drops[0].name, "align");
    }

    // ====================================================================
    // UI85 — Flutter flex gap (#14804)
    // ====================================================================

    #[test]
    fn row_gap_preserves_row_and_inserts_horizontal_separators() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            flex_node_with_part("Row", "items", vec![text_node("one"), text_node("two")]),
        );
        let s = style_with_part(
            "X",
            "items",
            vec![StyleProp {
                name: "gap".into(),
                value: "12px".into(),
            }],
        );

        let out = from_pipeline(&m, &l, &s).expect("ok").output;

        assert!(out.contains("Row(\n"), "got:\n{out}");
        assert!(
            out.contains("children: _mosaicWithGap(<Widget>["),
            "got:\n{out}"
        );
        assert!(out.contains("], 12, Axis.horizontal)"), "got:\n{out}");
        assert!(out.contains("SizedBox(width: gap)"), "got:\n{out}");
        assert_eq!(out.matches("List<Widget> _mosaicWithGap(").count(), 1);
    }

    // ====================================================================
    // #15249 -- per-edge padding
    // ====================================================================

    /// Four different edges survive, in `fromLTRB` order.
    ///
    /// Before this, no Flutter part could render asymmetric padding at all:
    /// the container writer fanned one value out with `EdgeInsets.all`, and
    /// the styled-box writer wrote `EdgeInsets.symmetric(horizontal: N)`,
    /// whose omitted axis defaults to ZERO. Trestle's `task-detail` authors
    /// `15 / 16 / 16 / 47` and rendered `15` on every side.
    ///
    /// The values are deliberately all different, so a transposed argument
    /// order fails rather than passing by symmetry.
    #[test]
    fn four_distinct_padding_edges_survive_in_ltrb_order() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            flex_node_with_part("Row", "detail", vec![text_node("one")]),
        );
        let s = style_with_part(
            "X",
            "detail",
            vec![
                StyleProp {
                    name: "padding-top".into(),
                    value: "15".into(),
                },
                StyleProp {
                    name: "padding-right".into(),
                    value: "16".into(),
                },
                StyleProp {
                    name: "padding-bottom".into(),
                    value: "17".into(),
                },
                StyleProp {
                    name: "padding-left".into(),
                    value: "47".into(),
                },
            ],
        );
        let out = from_pipeline(&m, &l, &s).expect("ok").output;
        assert!(
            out.contains("EdgeInsets.fromLTRB(47, 15, 16, 17)"),
            "expected the four authored edges in LTRB order:\n{out}"
        );
    }

    /// A longhand overrides the shorthand edge by edge, as CSS resolves it,
    /// and an edge nobody mentions falls back to the shorthand.
    #[test]
    fn a_padding_longhand_overrides_the_shorthand_on_its_own_edge() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            flex_node_with_part("Row", "detail", vec![text_node("one")]),
        );
        let s = style_with_part(
            "X",
            "detail",
            vec![
                StyleProp {
                    name: "padding".into(),
                    value: "8".into(),
                },
                StyleProp {
                    name: "padding-left".into(),
                    value: "32".into(),
                },
            ],
        );
        let out = from_pipeline(&m, &l, &s).expect("ok").output;
        assert!(
            out.contains("EdgeInsets.fromLTRB(32, 8, 8, 8)"),
            "the longhand must win on its edge only:\n{out}"
        );
    }

    /// Uniform padding still emits the narrow `all` form.
    ///
    /// This is the control for the two tests above: without it, they would
    /// also pass if the emitter had started writing `fromLTRB` for
    /// everything, which would be correct but needlessly unreadable.
    #[test]
    fn uniform_padding_still_emits_the_all_form() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            flex_node_with_part("Row", "detail", vec![text_node("one")]),
        );
        let s = style_with_part(
            "X",
            "detail",
            vec![StyleProp {
                name: "padding".into(),
                value: "8".into(),
            }],
        );
        let out = from_pipeline(&m, &l, &s).expect("ok").output;
        assert!(out.contains("EdgeInsets.all(8)"), "got:\n{out}");
        assert!(
            !out.contains("fromLTRB"),
            "four equal edges do not need the long form:\n{out}"
        );
    }

    // ====================================================================
    // #15225 residue -- `border-radius` on a CONTAINER (the other writer)
    // ====================================================================

    /// A styled container keeps its authored `border-radius`.
    ///
    /// #15225 fixed this in `emit_styled_box` only, and left a comment there
    /// saying `emit_container` already handled the radius. It did not: that
    /// decoration read background, border and elevation and never looked at
    /// the radius, so every container-shaped part rendered square. Trestle's
    /// `task-card` authors `border-radius: 13` and emitted
    /// `BoxDecoration(color:.., border:.., boxShadow:..)` with none.
    ///
    /// Nothing caught it: the whole suite passed both before and after the
    /// fix, because no test asserted on this writer's radius at all.
    ///
    /// Asserted as one adjacent string rather than two `contains` calls, so
    /// it pins the radius INSIDE this decoration and in the documented
    /// argument order -- `out.contains("BorderRadius.circular(13)")` alone
    /// would pass on a radius emitted anywhere in the file.
    #[test]
    fn a_styled_container_keeps_its_border_radius() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            flex_node_with_part("Row", "card", vec![text_node("one")]),
        );
        let s = style_with_part(
            "X",
            "card",
            vec![
                StyleProp {
                    name: "border-width".into(),
                    value: "1".into(),
                },
                StyleProp {
                    name: "border-color".into(),
                    value: "#352e25".into(),
                },
                StyleProp {
                    name: "border-radius".into(),
                    value: "13".into(),
                },
            ],
        );

        let out = from_pipeline(&m, &l, &s).expect("ok").output;
        assert!(
            out.contains(
                "border: Border.all(color: const Color(0xFF352E25), width: 1), \
                 borderRadius: BorderRadius.circular(13)"
                    .replace("                 ", "")
                    .as_str()
            ),
            "a uniform-bordered container must carry its radius:\n{out}"
        );
    }

    /// A PER-EDGE border keeps the radius in a separate clip, because
    /// Flutter throws when the radius is placed on the same decoration.
    ///
    /// `Border.paint` raises "A borderRadius can only be given on borders
    /// with uniform colors" the moment a non-uniform `Border(...)` carries
    /// one, taking out the widget and everything above it in any debug or
    /// profile build. Trestle authors exactly this shape on `board-card` and
    /// `board-card-crit` (a 3px left accent plus `border-radius: 9`), so the
    /// gate is load-bearing rather than defensive.
    ///
    /// The uniform case above is this test's control: without it, asserting
    /// an absence here would also pass if the emitter had simply stopped
    /// emitting radii altogether.
    #[test]
    fn a_per_edge_bordered_container_clips_to_the_authored_radius() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            flex_node_with_part("Row", "card", vec![text_node("one")]),
        );
        let s = style_with_part(
            "X",
            "card",
            vec![
                StyleProp {
                    name: "border-width".into(),
                    value: "1".into(),
                },
                StyleProp {
                    name: "border-color".into(),
                    value: "#352e25".into(),
                },
                StyleProp {
                    name: "border-left-width".into(),
                    value: "3".into(),
                },
                StyleProp {
                    name: "border-left-color".into(),
                    value: "#e26a52".into(),
                },
                StyleProp {
                    name: "border-radius".into(),
                    value: "9".into(),
                },
            ],
        );

        let out = from_pipeline(&m, &l, &s).expect("ok").output;
        assert!(
            out.contains("border: Border(top:"),
            "expected the per-edge form:\n{out}"
        );
        assert!(
            out.contains("ClipRRect(") && out.contains("borderRadius: BorderRadius.circular(9)"),
            "a non-uniform border must be clipped by a separate rounded wrapper:\n{out}"
        );
        assert!(
            dropped_style_properties(&m, &l, &s)
                .iter()
                .all(|drop| drop.name != "border-radius"),
            "the applied clip radius must not remain reported as dropped"
        );
    }

    #[test]
    fn radius_only_row_gets_a_decoration_wrapper() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            flex_node_with_part("Row", "timeline", vec![text_node("one")]),
        );
        let s = style_with_part(
            "X",
            "timeline",
            vec![StyleProp {
                name: "border-radius".into(),
                value: "4".into(),
            }],
        );

        let out = from_pipeline(&m, &l, &s).expect("ok").output;
        assert!(
            out.contains("decoration: BoxDecoration(borderRadius: BorderRadius.circular(4))"),
            "a radius-only flex container needs a real decoration wrapper:\n{out}"
        );
        assert!(dropped_style_properties(&m, &l, &s).is_empty());
    }

    #[test]
    fn column_gap_inserts_vertical_separators() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            flex_node_with_part("Column", "items", vec![text_node("one"), text_node("two")]),
        );
        let s = style_with_part(
            "X",
            "items",
            vec![StyleProp {
                name: "gap".into(),
                value: "7".into(),
            }],
        );

        let out = from_pipeline(&m, &l, &s).expect("ok").output;

        assert!(out.contains("Column(\n"), "got:\n{out}");
        assert!(out.contains("], 7, Axis.vertical)"), "got:\n{out}");
        assert!(out.contains("SizedBox(height: gap)"), "got:\n{out}");
    }

    #[test]
    fn gap_wraps_the_evaluated_conditional_child_list() {
        let m = component("X", vec![slot("visible", SlotType::Bool, true)], vec![]);
        let l = layout(
            "X",
            flex_node_with_part(
                "Row",
                "items",
                vec![
                    text_node("always"),
                    if_node(
                        LayoutPropValue::SlotRef("visible".into()),
                        vec![text_node("sometimes")],
                    ),
                ],
            ),
        );
        let s = style_with_part(
            "X",
            "items",
            vec![StyleProp {
                name: "gap".into(),
                value: "5px".into(),
            }],
        );

        let out = from_pipeline(&m, &l, &s).expect("ok").output;

        let list_start = out
            .find("children: _mosaicWithGap(<Widget>[")
            .expect("gap must wrap the child list");
        let conditional = out
            .find("_mosaicTruthy(visible)")
            .expect("conditional child must remain inside the list");
        let call_end = out
            .find("], 5, Axis.horizontal)")
            .expect("gap helper call must close after the list");
        assert!(
            list_start < conditional && conditional < call_end,
            "got:\n{out}"
        );
    }

    #[test]
    fn gap_helper_is_omitted_without_an_applicable_flex_gap() {
        let m = component("X", vec![], vec![]);
        let plain_row = layout("X", node_with("Row", vec![], vec![text_node("one")]));
        let plain = from_pipeline(&m, &plain_row, &empty_style("X"))
            .expect("ok")
            .output;
        assert!(!plain.contains("_mosaicWithGap"), "got:\n{plain}");

        let stack = layout(
            "X",
            flex_node_with_part("Stack", "overlay", vec![text_node("one"), text_node("two")]),
        );
        let stack_style = style_with_part(
            "X",
            "overlay",
            vec![StyleProp {
                name: "gap".into(),
                value: "9px".into(),
            }],
        );
        let unsupported = from_pipeline(&m, &stack, &stack_style).expect("ok").output;
        assert!(
            !unsupported.contains("_mosaicWithGap"),
            "got:\n{unsupported}"
        );
    }

    #[test]
    fn path_circle_lowers_to_container_with_box_shape_circle() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "Stack",
                vec![],
                vec![path_node(
                    "moon-disc",
                    "circle",
                    &[("cx", 17.0), ("cy", 17.0), ("r", 17.0)],
                )],
            ),
        );
        let s = style_with_part(
            "X",
            "moon-disc",
            vec![
                StyleProp {
                    name: "background".into(),
                    value: "#b3a99c".into(),
                },
                StyleProp {
                    name: "border-color".into(),
                    value: "#1a1714".into(),
                },
                StyleProp {
                    name: "border-width".into(),
                    value: "2px".into(),
                },
            ],
        );
        let r = from_pipeline(&m, &l, &s).expect("ok");
        assert!(
            r.output.contains(
                "BoxDecoration(shape: BoxShape.circle, color: const Color(0xFFB3A99C), border: Border.all(color: const Color(0xFF1A1714), width: 2))"
            ),
            "got:\n{}",
            r.output
        );
        assert!(
            r.output
                .contains("Positioned(left: 0, top: 0, child: Container(width: 34, height: 34,"),
            "circle inside a Stack must be Positioned at cx-r/cy-r, got:\n{}",
            r.output
        );
    }

    #[test]
    fn path_circle_offset_center_computes_position_from_radius() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "Stack",
                vec![],
                vec![path_node(
                    "moon-bite",
                    "circle",
                    &[("cx", 22.0), ("cy", 12.0), ("r", 17.0)],
                )],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).expect("ok");
        assert!(
            r.output.contains("Positioned(left: 5, top: -5,"),
            "left/top must be cx-r/cy-r, got:\n{}",
            r.output
        );
    }

    /// `Positioned` panics at runtime unless it's a direct `Stack`
    /// child — a bare status-dot `Path` with no siblings must render
    /// unwrapped, not crash.
    #[test]
    fn path_circle_outside_stack_renders_unwrapped() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "Box",
                vec![],
                vec![path_node(
                    "dot",
                    "circle",
                    &[("cx", 4.0), ("cy", 4.0), ("r", 4.0)],
                )],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).expect("ok");
        assert!(
            !r.output.contains("Positioned("),
            "Positioned outside a Stack would panic at runtime; got:\n{}",
            r.output
        );
        assert!(
            r.output.contains("Container(width: 8, height: 8,"),
            "got:\n{}",
            r.output
        );
    }

    #[test]
    fn path_line_lowers_to_custom_paint_with_line_painter() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "Stack",
                vec![],
                vec![path_node(
                    "tick",
                    "line",
                    &[("x1", 4.0), ("y1", 4.0), ("x2", 12.0), ("y2", 12.0)],
                )],
            ),
        );
        let s = style_with_part(
            "X",
            "tick",
            vec![
                StyleProp {
                    name: "border-color".into(),
                    value: "#ffffff".into(),
                },
                StyleProp {
                    name: "border-width".into(),
                    value: "2px".into(),
                },
            ],
        );
        let r = from_pipeline(&m, &l, &s).expect("ok");
        assert!(
            r.output.contains(
                "_MosaicLinePainter(start: const Offset(4, 4), end: const Offset(12, 12), fill: null, stroke: const Color(0xFFFFFFFF), strokeWidth: 2))"
            ),
            "got:\n{}",
            r.output
        );
        assert!(r
            .output
            .contains("class _MosaicLinePainter extends CustomPainter"));
    }

    #[test]
    fn path_curve_lowers_to_custom_paint_with_curve_painter() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "Stack",
                vec![],
                vec![path_node(
                    "arrow",
                    "curve",
                    &[
                        ("x1", 0.0),
                        ("y1", 0.0),
                        ("cx", 10.0),
                        ("cy", -5.0),
                        ("x2", 20.0),
                        ("y2", 0.0),
                    ],
                )],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).expect("ok");
        assert!(
            r.output.contains(
                "_MosaicCurvePainter(start: const Offset(0, 0), control: const Offset(10, -5), end: const Offset(20, 0), fill: null, stroke: null, strokeWidth: 0))"
            ),
            "got:\n{}",
            r.output
        );
        assert!(r
            .output
            .contains("class _MosaicCurvePainter extends CustomPainter"));
    }

    #[test]
    fn path_helpers_are_emitted_exactly_once_and_only_when_used() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "Stack",
                vec![],
                vec![
                    path_node(
                        "a",
                        "line",
                        &[("x1", 0.0), ("y1", 0.0), ("x2", 1.0), ("y2", 1.0)],
                    ),
                    path_node(
                        "b",
                        "line",
                        &[("x1", 2.0), ("y1", 2.0), ("x2", 3.0), ("y2", 3.0)],
                    ),
                ],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        let count = out
            .matches("class _MosaicLinePainter extends CustomPainter")
            .count();
        assert_eq!(
            count, 1,
            "expected the shared painter class exactly once, got {count}:\n{out}"
        );

        let m2 = component("Y", vec![], vec![]);
        let l2 = layout("Y", node_with("Box", vec![], vec![]));
        let out2 = from_pipeline(&m2, &l2, &empty_style("Y")).unwrap().output;
        assert!(
            !out2.contains("_MosaicLinePainter") && !out2.contains("_MosaicCurvePainter"),
            "a layout with no Path must not pay for the painter helpers, got:\n{out2}"
        );
    }

    #[test]
    fn path_missing_kind_is_a_clear_error() {
        let m = component("X", vec![], vec![]);
        let l = layout("X", node_with("Path", vec![], vec![]));
        let err = from_pipeline(&m, &l, &empty_style("X")).unwrap_err();
        assert!(matches!(err, PipelineEmitError::UnknownPrimitive(msg) if msg.contains("kind")));
    }

    #[test]
    fn path_missing_coordinate_is_a_clear_error_not_a_default() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "Path",
                vec![LayoutProp {
                    name: "kind".to_string(),
                    value: LayoutPropValue::Keyword("circle".to_string()),
                }],
                vec![],
            ),
        );
        let err = from_pipeline(&m, &l, &empty_style("X")).unwrap_err();
        assert!(matches!(err, PipelineEmitError::UnknownPrimitive(msg) if msg.contains("cx")));
    }

    #[test]
    fn path_slot_bound_circle_centre_becomes_a_dart_expression() {
        // #16926: a bound centre was a compile error, so no data-driven
        // circle could render. The authored `cx - r` is now Dart source.
        let m = component("X", vec![], vec![]);
        let mut circle = path_node("dot", "circle", &[("cy", 5.0), ("r", 5.0)]);
        circle.props.push(LayoutProp {
            name: "cx".to_string(),
            value: LayoutPropValue::SlotRef("dot-x".to_string()),
        });
        let l = layout("X", node_with("Stack", vec![], vec![circle]));
        let out = from_pipeline(&m, &l, &empty_style("X")).expect("ok").output;
        assert!(
            out.contains("Positioned(left: ((double v) => v.isFinite ? v : 0.0)((dotX).toDouble()) - 5, top: 5 - 5,"),
            "{out}"
        );
        assert!(out.contains("Container(width: 10, height: 10,"), "{out}");
    }

    #[test]
    fn path_line_binds_for_item_coordinates_without_const() {
        // SpiceWorkbench's waveform shape: each segment is a list element.
        let m = component("X", vec![], vec![]);
        let mut line = path_node("segment", "line", &[("y2", 188.0)]);
        for (name, expr) in [("x1", "segment[0]"), ("y1", "segment[1]"), ("x2", "segment[2]")] {
            line.props.push(LayoutProp {
                name: name.to_string(),
                value: LayoutPropValue::Expr(expr.to_string()),
            });
        }
        let l = layout("X", line);
        let out = from_pipeline(&m, &l, &empty_style("X")).expect("ok").output;
        assert!(
            out.contains("start: Offset(((double v) => v.isFinite ? v : 0.0)((segment[0]).toDouble()), ((double v) => v.isFinite ? v : 0.0)((segment[1]).toDouble()))"),
            "{out}"
        );
        assert!(out.contains("end: Offset(((double v) => v.isFinite ? v : 0.0)((segment[2]).toDouble()), 188)"), "{out}");
        assert!(
            out.contains(
                "size: Size(<double>[((double v) => v.isFinite ? v : 0.0)((segment[0]).toDouble()), ((double v) => v.isFinite ? v : 0.0)((segment[2]).toDouble())].fold(0.0, (a, b) => b > a ? b : a), <double>[((double v) => v.isFinite ? v : 0.0)((segment[1]).toDouble()), 188].fold(0.0, (a, b) => b > a ? b : a))"
            ),
            "{out}"
        );
        assert!(!out.contains("const Offset((segment"), "{out}");
    }

    #[test]
    fn path_bound_radius_is_floored_at_zero() {
        // `Container(width: -10)` fails Flutter's constraint assertion.
        let m = component("X", vec![], vec![]);
        let mut circle = path_node("dot", "circle", &[("cx", 10.0), ("cy", 10.0)]);
        circle.props.push(LayoutProp {
            name: "r".to_string(),
            value: LayoutPropValue::Expr("size".to_string()),
        });
        let out = from_pipeline(&m, &layout("X", circle), &empty_style("X"))
            .expect("ok")
            .output;
        let r = "(((double v) => v.isFinite ? v : 0.0)((size).toDouble())).clamp(0.0, double.infinity)";
        assert!(out.contains(&format!("Container(width: 2 * {r}, height: 2 * {r},")), "{out}");
    }

    #[test]
    fn path_bound_coordinate_with_an_unsafe_slot_name_is_refused() {
        let m = component("X", vec![], vec![]);
        let mut circle = path_node("dot", "circle", &[("cy", 1.0), ("r", 1.0)]);
        circle.props.push(LayoutProp {
            name: "cx".to_string(),
            value: LayoutPropValue::SlotRef("x); evil(".to_string()),
        });
        let l = layout("X", circle);
        let err = from_pipeline(&m, &l, &empty_style("X")).unwrap_err();
        assert!(matches!(err, PipelineEmitError::UnsafeSlotName(_)), "{err:?}");
    }

    #[test]
    fn path_arc_kind_is_a_named_stretch_goal_not_a_generic_error() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node_with(
                "Path",
                vec![LayoutProp {
                    name: "kind".to_string(),
                    value: LayoutPropValue::Keyword("arc".to_string()),
                }],
                vec![],
            ),
        );
        let err = from_pipeline(&m, &l, &empty_style("X")).unwrap_err();
        assert!(
            matches!(err, PipelineEmitError::UnknownPrimitive(msg) if msg.contains("not yet supported"))
        );
    }

    // ====================================================================
    // #13176 — `HostProgressRing`
    // ====================================================================

    fn progress_ring_node(part: &str, props: Vec<LayoutProp>) -> LayoutNode {
        LayoutNode {
            tag: "HostProgressRing".into(),
            part_name: Some(part.to_string()),
            props,
            children: Vec::new(),
        }
    }

    fn value_prop(value: f64) -> LayoutProp {
        LayoutProp {
            name: "value".to_string(),
            value: LayoutPropValue::Number(value),
        }
    }

    #[test]
    fn host_progress_ring_lowers_to_sized_circular_progress_indicator() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            progress_ring_node("ring-circle", vec![value_prop(42.0)]),
        );
        let s = style_with_part(
            "X",
            "ring-circle",
            vec![
                StyleProp {
                    name: "width".into(),
                    value: "34px".into(),
                },
                StyleProp {
                    name: "height".into(),
                    value: "34px".into(),
                },
            ],
        );
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        assert!(out.contains("SizedBox(width: 34"), "got:\n{out}");
        assert!(out.contains("height: 34"), "got:\n{out}");
        assert!(
            out.contains("CircularProgressIndicator(value: (42).toDouble() / 100.0)"),
            "got:\n{out}"
        );
    }

    #[test]
    fn host_progress_ring_value_accepts_slot_binding() {
        let m = component(
            "X",
            vec![slot("ring-percent-value", SlotType::Number, true)],
            vec![],
        );
        let l = layout(
            "X",
            progress_ring_node(
                "ring-circle",
                vec![LayoutProp {
                    name: "value".to_string(),
                    value: LayoutPropValue::SlotRef("ring-percent-value".to_string()),
                }],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            out.contains("CircularProgressIndicator(value: (ringPercentValue).toDouble() / 100.0)"),
            "value must accept a live slot binding (unlike Path's geometry props), got:\n{out}"
        );
    }

    #[test]
    fn host_progress_ring_missing_value_is_a_clear_error() {
        let m = component("X", vec![], vec![]);
        let l = layout("X", progress_ring_node("ring-circle", vec![]));
        let err = from_pipeline(&m, &l, &empty_style("X")).unwrap_err();
        assert!(
            matches!(err, PipelineEmitError::UnknownPrimitive(ref msg) if msg.contains("value")),
            "{err:?}"
        );
    }

    #[test]
    fn host_progress_ring_a11y_label_lowers_to_semantics() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            progress_ring_node(
                "ring-circle",
                vec![
                    value_prop(10.0),
                    LayoutProp {
                        name: "a11y-label".to_string(),
                        value: LayoutPropValue::String("Workspace progress".to_string()),
                    },
                ],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            out.contains("Semantics(label: \"Workspace progress\", child: SizedBox("),
            "got:\n{out}"
        );
    }

    #[test]
    fn host_progress_ring_without_size_style_omits_sized_box_dimensions() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            progress_ring_node("ring-circle", vec![value_prop(50.0)]),
        );
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(out.contains("SizedBox(child:"), "got:\n{out}");
        assert!(!out.contains("width:"), "got:\n{out}");
        assert!(!out.contains("height:"), "got:\n{out}");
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
                    mosstyle_compiler::StateStyle {
                        state: "danger".to_string(),
                        slot: Some("variant".to_string()),
                        slot_is_bool: false,
                        props: vec![StyleProp {
                            name: "background".to_string(),
                            value: "#dc3545".to_string(),
                        }],
                        transitions: vec![],
                    },
                    mosstyle_compiler::StateStyle {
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

        assert!(out.contains("_mosaicTruthy(disabled)"), "got:\n{out}");
        // r#"disabled == "disabled""# is what the enum shape would emit for a bool slot. It is
        // always false, which is the silent no-op UI57 fixes (#14639).
        assert!(!out.contains(r#"disabled == "disabled""#), "got:\n{out}");
        // The enum axis in the same component must be untouched.
        assert!(out.contains(r#"variant == "danger""#), "got:\n{out}");
    }

    // ---- story fixtures (#14459) -------------------------------------

    fn fixture_main_dart(slots: Vec<SlotDecl>, values: &[(&str, &str)]) -> String {
        let m = component("Badge", slots, vec![]);
        from_pipeline_with_options(
            &m,
            &layout("Badge", node("Box")),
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
        .project
        .unwrap()
        .main_dart
    }

    #[test]
    fn fixtures_replace_the_generated_sample_fallback() {
        let main_dart = fixture_main_dart(
            vec![
                slot("label", SlotType::Text, true),
                slot(
                    "variant",
                    SlotType::OneOf(vec!["primary".into(), "danger".into()]),
                    false,
                ),
            ],
            &[("label", "Overdue"), ("variant", "danger")],
        );

        assert!(
            main_dart.contains(r#"mosaicString(_hostProps, "label", "Overdue")"#),
            "got:\n{main_dart}"
        );
        assert!(
            main_dart.contains(r#"mosaicString(_hostProps, "variant", "danger")"#),
            "got:\n{main_dart}"
        );
        // The sample the fixture displaced must be gone, not merely outranked.
        assert!(!main_dart.contains("Sample Label"), "got:\n{main_dart}");
        assert!(!main_dart.contains(r#""primary""#), "got:\n{main_dart}");
    }

    /// #15428: list fixtures render as const typed Dart lists, and `$` is
    /// escaped so it cannot interpolate.
    #[test]
    fn list_fixtures_render_as_const_dart_lists() {
        let rows =
            mosmodel_compiler::SlotType::List(Box::new(mosmodel_compiler::ListInnerType::List(
                Box::new(mosmodel_compiler::ListInnerType::Text),
            )));
        let text =
            mosmodel_compiler::SlotType::List(Box::new(mosmodel_compiler::ListInnerType::Text));
        assert_eq!(
            dart_literal_for_fixture(&rows, r#"[["Board","$x"]]"#),
            r#"const <List<String>>[<String>["Board", "\$x"]]"#
        );
        assert_eq!(
            dart_literal_for_fixture(&text, r#"["a"]"#),
            r#"const <String>["a"]"#
        );
        assert_eq!(dart_literal_for_fixture(&rows, r#"["flat"]"#), "const []");
    }

    #[test]
    fn fixtures_render_as_typed_dart_literals() {
        let main_dart = fixture_main_dart(
            vec![
                slot("count", SlotType::Number, false),
                slot("disabled", SlotType::Bool, false),
            ],
            &[("count", "42"), ("disabled", "true")],
        );

        // Typed, not quoted: these are arguments to mosaicDouble/mosaicBoolean,
        // so "42" and "true" as strings would not compile.
        assert!(
            main_dart.contains(r#"mosaicDouble(_hostProps, "count", 42.0)"#),
            "got:\n{main_dart}"
        );
        assert!(
            main_dart.contains(r#"mosaicBoolean(_hostProps, "disabled", true)"#),
            "got:\n{main_dart}"
        );
    }

    #[test]
    fn unparseable_fixtures_stay_valid_dart() {
        let main_dart = fixture_main_dart(
            vec![slot("count", SlotType::Number, false)],
            &[("count", "lots")],
        );

        // Emitting a bare `lots` would be a compile error in generated output,
        // which hides the bad fixture behind a build failure.
        assert!(
            main_dart.contains(r#"mosaicDouble(_hostProps, "count", "lots")"#),
            "got:\n{main_dart}"
        );
    }

    #[test]
    fn fixtures_are_escaped_in_dart_literals() {
        let main_dart = fixture_main_dart(
            vec![slot("label", SlotType::Text, true)],
            &[("label", r#"say "hi""#)],
        );

        assert!(
            main_dart.contains(r#"mosaicString(_hostProps, "label", "say \"hi\"")"#),
            "got:\n{main_dart}"
        );
    }

    #[test]
    fn require_runtime_ignores_fixtures() {
        let m = component("Badge", vec![slot("label", SlotType::Text, true)], vec![]);
        let main_dart = from_pipeline_with_options(
            &m,
            &layout("Badge", node("Box")),
            &empty_style("Badge"),
            &EmitOptions {
                emit_project: true,
                require_runtime: true,
                slot_values: [("label".to_string(), "Overdue".to_string())]
                    .into_iter()
                    .collect(),
                ..EmitOptions::default()
            },
        )
        .unwrap()
        .project
        .unwrap()
        .main_dart;

        // The strict shell demands every value from the host and has no
        // fallback to replace. A fixture must not become one, or the strict
        // build would silently gain a preview value it is defined not to have.
        assert!(!main_dart.contains("Overdue"), "got:\n{main_dart}");
        assert!(
            main_dart.contains(r#"mosaicRequiredString(_hostProps, "label")"#),
            "got:\n{main_dart}"
        );
    }

    // ====================================================================
    // max-width -- #14851. Flutter was the LAST of the eight backends to
    // drop it; the other seven were measured on a minimal probe, not
    // assumed.
    // ====================================================================

    #[test]
    fn max_width_wraps_the_part_in_a_constrained_box() {
        let m = component("Screen", vec![], vec![]);
        let l = layout("Screen", box_part("panel", vec![], vec![]));
        let s = style_with_part(
            "Screen",
            "panel",
            vec![StyleProp {
                name: "max-width".into(),
                value: "760px".into(),
            }],
        );
        let r = from_pipeline(&m, &l, &s).expect("ok");
        assert!(
            r.output.contains("BoxConstraints(maxWidth: 760)"),
            "got:\n{}",
            r.output
        );
    }

    #[test]
    fn a_capped_part_still_fills_up_to_the_cap() {
        // A ceiling is not a width. Without the fill the child sizes to its
        // CONTENT, where CSS gives a block `max-width: 760px` its parent's
        // width up to 760. Compose needed the same pairing (#14833).
        let m = component("Screen", vec![], vec![]);
        let l = layout("Screen", box_part("panel", vec![], vec![]));
        let s = style_with_part(
            "Screen",
            "panel",
            vec![StyleProp {
                name: "max-width".into(),
                value: "760px".into(),
            }],
        );
        let r = from_pipeline(&m, &l, &s).expect("ok");
        assert!(
            r.output.contains("width: double.infinity"),
            "got:\n{}",
            r.output
        );
    }

    #[test]
    fn a_part_with_no_max_width_gains_no_constrained_box() {
        // The wrapper sits around EVERY node; a missing guard would wrap the
        // whole package in an unconstrained ConstrainedBox.
        let m = component("Plain", vec![], vec![]);
        let l = layout("Plain", box_part("panel", vec![], vec![]));
        let s = style_with_part(
            "Plain",
            "panel",
            vec![StyleProp {
                name: "background".into(),
                value: "#222222".into(),
            }],
        );
        let r = from_pipeline(&m, &l, &s).expect("ok");
        assert!(!r.output.contains("ConstrainedBox"), "got:\n{}", r.output);
    }

    #[test]
    fn opacity_wraps_outside_the_width_cap() {
        // Order of the two wrappers: the opacity fades the capped box, not
        // the other way round. Same reasoning as `.alpha` coming first in
        // the Compose chain (#14708) -- a fade applied inside the constraint
        // would leave the constraint's own painting at full strength.
        let m = component("Both", vec![], vec![]);
        let l = layout("Both", box_part("panel", vec![], vec![]));
        let s = style_with_part(
            "Both",
            "panel",
            vec![
                StyleProp {
                    name: "max-width".into(),
                    value: "760px".into(),
                },
                StyleProp {
                    name: "opacity".into(),
                    value: "0.5".into(),
                },
            ],
        );
        let r = from_pipeline(&m, &l, &s).expect("ok");
        let opacity = r.output.find("Opacity(").expect("opacity emitted");
        let cap = r
            .output
            .find("ConstrainedBox(")
            .expect("constrained box emitted");
        assert!(opacity < cap, "got:\n{}", r.output);
    }

    // ====================================================================
    // opacity -- #14708.  Flutter has no opacity ARGUMENT; `Opacity` is a
    // widget that wraps a subtree, so these pin the wrapper, not a property.
    // ====================================================================

    #[test]
    fn authored_opacity_wraps_the_part_in_an_opacity_widget() {
        let m = component("Ghost", vec![], vec![]);
        let l = layout("Ghost", box_part("panel", vec![], vec![]));
        let s = style_with_part(
            "Ghost",
            "panel",
            vec![StyleProp {
                name: "opacity".into(),
                value: "0.5".into(),
            }],
        );

        let r = from_pipeline(&m, &l, &s).expect("ok");
        assert!(
            r.output.contains("Opacity("),
            "authored opacity must reach the tree, got:\n{}",
            r.output
        );
        assert!(r.output.contains("opacity: 0.5,"), "got:\n{}", r.output);
    }

    #[test]
    fn a_part_with_no_authored_opacity_gains_no_opacity_widget() {
        // The other direction: the wrapper sits around EVERY node, so a
        // missing guard would wrap the whole tree in `Opacity(opacity: 1.0)`
        // and quietly force a saveLayer on every component in the package.
        let m = component("Plain", vec![], vec![]);
        let l = layout("Plain", box_part("panel", vec![], vec![]));
        let s = style_with_part(
            "Plain",
            "panel",
            vec![StyleProp {
                name: "background".into(),
                value: "#222222".into(),
            }],
        );

        let r = from_pipeline(&m, &l, &s).expect("ok");
        assert!(!r.output.contains("Opacity("), "got:\n{}", r.output);
    }

    #[test]
    fn state_opacity_lowers_to_a_conditional_with_both_arms_double_typed() {
        // `state disabled { opacity : ... }` is the shape UI57's disabled
        // treatment is actually built from -- the toolkit authors it on eight
        // controls, and before #14708 every one of them dropped silently.
        let m = component("Ctl", vec![slot("disabled", SlotType::Bool, false)], vec![]);
        let l = layout(
            "Ctl",
            box_part(
                "control",
                vec![state_when("disabled", "( disabled )")],
                vec![],
            ),
        );
        let mut s = style_with_part("Ctl", "control", vec![]);
        s.parts[0].states = vec![mosstyle_compiler::StateStyle {
            slot: None,
            slot_is_bool: false,
            state: "disabled".into(),
            transitions: vec![],
            props: vec![StyleProp {
                name: "opacity".into(),
                value: "0.4".into(),
            }],
        }];

        let r = from_pipeline(&m, &l, &s).expect("ok");
        assert!(
            r.output.contains("? 0.4 : 1.0"),
            "the unstated base is fully opaque, and BOTH arms render as \
             doubles so the conditional cannot infer `num`, got:\n{}",
            r.output
        );
        assert!(r.output.contains("Opacity("), "got:\n{}", r.output);
    }

    #[test]
    fn opacity_reaches_a_nested_child_not_only_the_root() {
        // `emit_widget_tree` is a thin wrapper over `emit_widget_tree_inner`
        // precisely so that recursion carries the wrapper too. Pin that: a
        // child-only opacity is the case a per-return-site implementation
        // would have missed.
        let m = component("Nest", vec![], vec![]);
        let l = layout(
            "Nest",
            box_part("outer", vec![], vec![box_part("inner", vec![], vec![])]),
        );
        let s = StyleDef {
            component_name: "Nest".into(),
            parts: vec![PartStyle {
                name: "inner".into(),
                base: vec![StyleProp {
                    name: "opacity".into(),
                    value: "0.25".into(),
                }],
                transitions: vec![],
                states: vec![],
            }],
        };

        let r = from_pipeline(&m, &l, &s).expect("ok");
        assert!(r.output.contains("opacity: 0.25,"), "got:\n{}", r.output);
    }

    #[test]
    fn host_input_disabled_lowers_to_enabled_false() {
        // UI58 — Flutter spells it `enabled`, so the bound expression is
        // negated. Distinct from `readOnly`, which keeps focus (#14772).
        let m = component(
            "F",
            vec![
                slot("q", SlotType::Text, true),
                slot("off", SlotType::Bool, false),
            ],
            vec![],
        );
        let l = layout(
            "F",
            node_with(
                "HostInput",
                vec![
                    LayoutProp {
                        name: "value".into(),
                        value: LayoutPropValue::SlotRef("q".into()),
                    },
                    LayoutProp {
                        name: "disabled".into(),
                        value: LayoutPropValue::SlotRef("off".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("F"))
            .expect("emit ok")
            .output;
        assert!(out.contains("enabled: !("), "got:\n{out}");
        assert!(!out.contains("readOnly:"), "got:\n{out}");
    }
}

// =====================================================================
// #15142 -- HostInput part styles reach the widget
//
// `emit_host_input` took `_part_styles` and never read it, so no authored
// style reached a text input on Flutter at all. That is a geometry bug,
// not a cosmetic one: a bare `TextField` keeps Material's default
// decoration and the theme's own font, and measures 48.0 high where the
// `Text` it replaces measures 20.0 (real `flutter test`, real font). In a
// grid that makes the editing row taller than every display row (#15048).
//
// Measured progression, same harness:
//
//     bare TextField                       48.0   (+28)
//     + decoration from the part           24.0   (+4)
//     + text style from the part           21.0   (+1)
//
// These tests pin the lowering rules those measurements justified. They
// do not re-measure pixels -- there is no Flutter runtime here.
// =====================================================================
#[cfg(test)]
mod host_input_style_tests {
    use super::*;

    fn props(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn input_with_part(part: &str) -> LayoutNode {
        LayoutNode {
            tag: "HostInput".to_string(),
            part_name: Some(part.to_string()),
            props: Vec::new(),
            children: Vec::new(),
        }
    }

    fn styles(part: &str, css: &str) -> HashMap<String, String> {
        let mut m = HashMap::new();
        m.insert(part.to_string(), css.to_string());
        m
    }

    /// A zero border means "add no box", which is `InputBorder.none`. A
    /// zero-width `OutlineInputBorder` is NOT equivalent: it still
    /// reserves space and still paints a hairline.
    #[test]
    fn a_zero_border_becomes_input_border_none() {
        for value in ["0", "0px", "none"] {
            assert_eq!(
                host_input_border_expr(&props(&[("border", value)])).as_deref(),
                Some("InputBorder.none"),
                "border: {value}"
            );
        }
        assert_eq!(
            host_input_border_expr(&props(&[("border-width", "0px")])).as_deref(),
            Some("InputBorder.none")
        );
        assert_eq!(
            host_input_border_expr(&props(&[("border-style", "none")])).as_deref(),
            Some("InputBorder.none")
        );
    }

    /// REGRESSION. `parse_pixel_value` answers "0" for anything it cannot
    /// read, so routing a multi-token shorthand through it classified
    /// `1px solid #32463b` as a ZERO border and silently deleted the
    /// outline from every input that authored one -- caught on VisiCalc's
    /// formula bar. The parse here has to be strict.
    #[test]
    fn a_real_shorthand_border_is_not_mistaken_for_zero() {
        let got = host_input_border_expr(&props(&[("border", "1px solid #32463b")]));
        assert_eq!(
            got.as_deref(),
            Some("OutlineInputBorder(borderSide: BorderSide(color: const Color(0xFF32463B), width: 1))"),
            "a 1px border must survive as a real border"
        );
        assert!(
            !got.unwrap().contains("InputBorder.none"),
            "a non-zero border must never collapse to none"
        );
    }

    /// #16944 -- an outlined input already has the native shape object that
    /// can carry the authored corner radius. Losing it leaves Flutter's
    /// Material default in place and makes TaskApp's text fields disagree
    /// with every other backend.
    #[test]
    fn an_outlined_input_keeps_its_authored_border_radius() {
        let got = host_input_border_expr(&props(&[
            ("border", "1px solid #32463b"),
            ("border-radius", "8px"),
        ]));
        assert_eq!(
            got.as_deref(),
            Some(
                "OutlineInputBorder(borderSide: BorderSide(color: const Color(0xFF32463B), width: 1), borderRadius: BorderRadius.circular(8))"
            )
        );
    }

    #[test]
    fn a_borderless_input_keeps_its_authored_border_radius() {
        let got =
            host_input_border_expr(&props(&[("border-width", "0"), ("border-radius", "8px")]));
        assert_eq!(
            got.as_deref(),
            Some(
                "OutlineInputBorder(borderSide: BorderSide.none, borderRadius: BorderRadius.circular(8))"
            )
        );
    }

    /// A radius cannot be represented without an outline, and percentages
    /// have no context-independent pixel value. Neither case may invent a
    /// different input shape merely to silence the degradation reporter.
    #[test]
    fn an_unlowerable_input_radius_does_not_invent_an_outline() {
        assert_eq!(
            host_input_border_expr(&props(&[("border-radius", "8px")])),
            None
        );
        let got = host_input_border_expr(&props(&[
            ("border", "1px solid #32463b"),
            ("border-radius", "50%"),
        ]));
        assert_eq!(
            got.as_deref(),
            Some("OutlineInputBorder(borderSide: BorderSide(color: const Color(0xFF32463B), width: 1))")
        );
    }

    /// A style this emitter cannot draw is left to Material's default
    /// rather than silently redrawn as `solid`. The degradation reporter
    /// keeps that unsupported style visible (#12022), so approximating here
    /// would be a lie about what the author asked for.
    #[test]
    fn an_undrawable_border_style_is_left_alone() {
        assert_eq!(
            host_input_border_expr(&props(&[("border", "2px dashed #ff0000")])),
            None
        );
        assert_eq!(host_input_border_expr(&props(&[])), None);
    }

    /// `isDense` is as load-bearing as the padding: without it Material
    /// enforces a 48dp minimum that no `contentPadding` can undercut,
    /// which is most of the +28.
    #[test]
    fn padding_lowers_with_is_dense() {
        let got = host_input_decoration_arg(
            &input_with_part("cell-editor"),
            &styles("cell-editor", "padding: 0px; border: 0px"),
            None,
        )
        .expect("a styled part yields a decoration");
        assert!(got.contains("isDense: true"), "got: {got}");
        assert!(
            got.contains("contentPadding: EdgeInsets.all(0)"),
            "got: {got}"
        );
        assert!(got.contains("border: InputBorder.none"), "got: {got}");
    }

    /// `decoration:` is a named argument, so there must be exactly ONE
    /// producer of it. The hint used to be written on its own; if it ever
    /// splits back out, the generated Dart stops compiling. The Qt
    /// emitter has this exact defect today with `color` (#15155).
    #[test]
    fn the_hint_and_the_part_style_share_one_decoration() {
        let got = host_input_decoration_arg(
            &input_with_part("field"),
            &styles("field", "padding: 10px; background: #14221e"),
            Some("\"Enter a value\""),
        )
        .expect("decoration");
        assert!(got.contains("hintText: \"Enter a value\""), "got: {got}");
        assert!(
            got.contains("contentPadding: EdgeInsets.all(10)"),
            "got: {got}"
        );
        assert!(
            got.contains("fillColor: const Color(0xFF14221E)"),
            "got: {got}"
        );
        assert!(got.contains("filled: true"), "got: {got}");
        assert!(
            !got.contains("InputDecoration"),
            "this returns the ARGUMENTS only -- the caller wraps them exactly once: {got}"
        );
    }

    /// An unstyled input keeps emitting exactly what it always did, hint
    /// and all, so this change is inert for every part that authors
    /// nothing.
    #[test]
    fn an_unstyled_input_is_unchanged() {
        let node = LayoutNode {
            tag: "HostInput".to_string(),
            part_name: None,
            props: Vec::new(),
            children: Vec::new(),
        };
        assert_eq!(
            host_input_decoration_arg(&node, &HashMap::new(), None),
            None
        );
        assert_eq!(
            host_input_decoration_arg(&node, &HashMap::new(), Some("\"Due\"")).as_deref(),
            Some("hintText: \"Due\"")
        );
        assert_eq!(host_input_text_style_arg(&node, &HashMap::new()), None);
    }

    /// A `TextField` does not inherit `DefaultTextStyle`, so the font has
    /// to be handed to it explicitly -- that is what takes the delta from
    /// +4 to +1.
    #[test]
    fn font_and_colour_lower_onto_the_text_style() {
        let got = host_input_text_style_arg(
            &input_with_part("f"),
            &styles(
                "f",
                "color: #e3eee4; font-size: 13px; font-family: monospace",
            ),
        )
        .expect("text style");
        assert_eq!(
            got,
            "TextStyle(color: const Color(0xFFE3EEE4), fontSize: 13, fontFamily: \"monospace\")"
        );
    }

    /// #15166 -- `font: inherit` reaches the TextField.
    ///
    /// A Flutter `TextField` does NOT read the enclosing `DefaultTextStyle`
    /// the way a `Text` does, so an input authoring `font: inherit` rendered
    /// at the Material theme's font instead of the text beside it. Measured
    /// in a real `flutter test` with a real font, inside the cell's own text
    /// context:
    ///
    ///   display Text                19.0
    ///   editor without the font     24.0   (+5)
    ///   editor with it              20.0   (+1)
    #[test]
    fn an_input_asking_to_inherit_gets_the_enclosing_style() {
        let node = LayoutNode {
            tag: "HostInput".to_string(),
            part_name: Some("cell-editor".to_string()),
            props: vec![],
            children: vec![],
        };
        let mut styles = HashMap::new();
        styles.insert(
            "cell-editor".to_string(),
            "padding: 0px; border: 0px; font: inherit".to_string(),
        );
        assert!(
            inherits_enclosing_font(&node, &styles),
            "`font: inherit` must be recognised as asking to inherit"
        );
        // and the shorthand's long forms
        for authored in [
            "font-family: inherit",
            "font-size: inherit",
            "font: INHERIT",
        ] {
            let mut s2 = HashMap::new();
            s2.insert("cell-editor".to_string(), authored.to_string());
            assert!(inherits_enclosing_font(&node, &s2), "`{authored}`");
        }
    }

    /// ONLY an explicit `inherit` counts. CSS does not give a text input the
    /// surrounding font by default -- which is exactly why `font: inherit`
    /// is a standard reset -- so applying the enclosing style to every
    /// unstyled input would diverge from the web backends rather than agree
    /// with them.
    #[test]
    fn an_input_that_did_not_ask_does_not_inherit() {
        let node = LayoutNode {
            tag: "HostInput".to_string(),
            part_name: Some("plain".to_string()),
            props: vec![],
            children: vec![],
        };
        for authored in [
            "padding: 4px",
            "font-size: 13px",
            "font-family: monospace",
            "color: #fff",
        ] {
            let mut styles = HashMap::new();
            styles.insert("plain".to_string(), authored.to_string());
            assert!(
                !inherits_enclosing_font(&node, &styles),
                "`{authored}` did not ask to inherit"
            );
        }
        // and a part with no style at all, or no part name
        assert!(!inherits_enclosing_font(&node, &HashMap::new()));
        let anon = LayoutNode {
            tag: "HostInput".to_string(),
            part_name: None,
            props: vec![],
            children: vec![],
        };
        assert!(!inherits_enclosing_font(&anon, &HashMap::new()));
    }

    /// THE CALL SITE, not just the predicate. Both tests above call
    /// `inherits_enclosing_font` directly and keep passing if the gate is
    /// deleted from `emit_host_input` -- verified by deleting it. A guard
    /// has to be pinned where it is WIRED, which is the third time that has
    /// bitten in this file.
    #[test]
    fn the_emitted_input_honours_the_gate() {
        fn prop(name: &str, value: &str) -> StyleProp {
            StyleProp {
                name: name.to_string(),
                value: value.to_string(),
            }
        }
        fn emit(editor_style: &str) -> String {
            let m = MosmodelComponent {
                component: "X".to_string(),
                slots: vec![],
                emits: vec![],
            };
            // a styled cell (which merges a text style) wrapping an input
            let l = LayoutDef {
                component_name: "X".to_string(),
                root: LayoutNode {
                    tag: "Box".to_string(),
                    part_name: Some("cell".to_string()),
                    props: vec![],
                    children: vec![LayoutNode {
                        tag: "HostInput".to_string(),
                        part_name: Some("editor".to_string()),
                        props: vec![],
                        children: vec![],
                    }],
                },
            };
            let mut editor_base = vec![prop("padding", "0px")];
            if !editor_style.is_empty() {
                let (name, value) = editor_style.split_once(':').expect("name: value");
                editor_base.push(prop(name.trim(), value.trim()));
            }
            let style = StyleDef {
                component_name: "X".to_string(),
                parts: vec![
                    PartStyle {
                        name: "cell".to_string(),
                        base: vec![
                            prop("color", "#e3eee4"),
                            prop("font-size", "13"),
                            prop("background", "#1e1e1e"),
                        ],
                        transitions: vec![],
                        states: vec![],
                    },
                    PartStyle {
                        name: "editor".to_string(),
                        base: editor_base,
                        transitions: vec![],
                        states: vec![],
                    },
                ],
            };
            from_pipeline(&m, &l, &style).expect("emits").output
        }

        // Assert on the TEXTFIELD's own slice. Asserting over the whole
        // output matched the `DefaultTextStyle.merge` line, which has always
        // contained that byte sequence -- so the test passed with the entire
        // feature reverted. Fourth vacuous assertion in this area; the
        // negative half below was the only thing pinning anything.
        let asked = emit("font: inherit");
        let asked_field = asked
            .split("TextField(")
            .nth(1)
            .expect("a TextField is emitted");
        assert!(
            asked_field.contains("style: TextStyle(color: const Color(0xFFE3EEE4), fontSize: 13)"),
            "an input asking to inherit must carry the cell's style: {asked_field}"
        );

        let did_not_ask = emit("");
        let field = did_not_ask
            .split("TextField(")
            .nth(1)
            .expect("a TextField is emitted");
        assert!(
            !field.contains("style: TextStyle"),
            "an input that did not ask must NOT be given the enclosing style: {field}"
        );
    }

    /// An UNREADABLE enclosing font-size must not reach the input as
    /// `fontSize: 0`.
    ///
    /// The merge copy reads `font-size` through `parse_pixel_value`, whose
    /// contract is "0 on anything unreadable" -- harmless for a `Text`,
    /// which the theme still sizes, but on a `TextField` a zero size is an
    /// editor the user cannot see or place a cursor in. Threading the merge
    /// copy verbatim walked straight around the invariant
    /// `inherit_is_dropped_rather_than_invented` pins for the explicit path.
    #[test]
    fn an_unreadable_inherited_font_size_is_not_threaded_as_zero() {
        fn prop(name: &str, value: &str) -> StyleProp {
            StyleProp {
                name: name.to_string(),
                value: value.to_string(),
            }
        }
        for bad in ["90%", "0.9rem", "inherit", "large", "-4px"] {
            let m = MosmodelComponent {
                component: "X".to_string(),
                slots: vec![],
                emits: vec![],
            };
            let l = LayoutDef {
                component_name: "X".to_string(),
                root: LayoutNode {
                    tag: "Box".to_string(),
                    part_name: Some("cell".to_string()),
                    props: vec![],
                    children: vec![LayoutNode {
                        tag: "HostInput".to_string(),
                        part_name: Some("editor".to_string()),
                        props: vec![],
                        children: vec![],
                    }],
                },
            };
            let style = StyleDef {
                component_name: "X".to_string(),
                parts: vec![
                    PartStyle {
                        name: "cell".to_string(),
                        base: vec![prop("font-size", bad), prop("background", "#1e1e1e")],
                        transitions: vec![],
                        states: vec![],
                    },
                    PartStyle {
                        name: "editor".to_string(),
                        base: vec![prop("font", "inherit")],
                        transitions: vec![],
                        states: vec![],
                    },
                ],
            };
            let out = from_pipeline(&m, &l, &style).expect("emits").output;
            let field = out.split("TextField(").nth(1).expect("a TextField");
            assert!(
                !field.contains("fontSize: 0"),
                "`{bad}` reached the editor as a zero size: {field}"
            );
        }
    }

    /// A NEGATIVE width must not reach `BorderSide`. Its constructor
    /// asserts `width >= 0.0`, so a negative one type-checks and then
    /// throws when the widget builds, taking out the input and its whole
    /// ancestry. `per_edge_border_expr` has guarded this for a while; the
    /// first draft of `host_input_border_expr` reintroduced it.
    #[test]
    fn a_negative_border_width_never_reaches_border_side() {
        for value in ["-5px solid #ff0000", "-0.5px solid #ff0000"] {
            let got = host_input_border_expr(&props(&[("border", value)]));
            assert!(
                got.is_none(),
                "border: {value} must fall back to Material's default, got {got:?}"
            );
        }
        assert!(
            host_input_border_expr(&props(&[
                ("border-width", "-3px"),
                ("border-color", "#ff0000"),
            ]))
            .is_none(),
            "a negative border-width must not emit a BorderSide"
        );
    }

    /// `is_finite` alone does not keep generated Dart compiling: Rust's
    /// `Display` for f64 never uses exponent notation, so a finite 1e300
    /// becomes a 301-digit bare literal that Dart rejects outright
    /// (`integer_literal_imprecise_as_double`), breaking the build of the
    /// entire generated app from one authored value.
    #[test]
    fn an_absurd_pixel_value_falls_back_rather_than_emitting_300_digits() {
        assert_eq!(parse_pixel_value("1e300px"), "0");
        assert_eq!(parse_pixel_value("-1e300px"), "0");
        assert!(
            parse_pixel_value("1e300px").len() < 8,
            "the fallback must be short, not a giant literal"
        );
        // ...and the same must hold on the BORDER width path, which does
        // NOT go through `parse_pixel_value`. The first fix capped only
        // the shared helper and left this one emitting the 301-digit
        // literal.
        assert_eq!(
            host_input_border_expr(&props(&[("border", "1e300px solid #ff0000")])),
            None,
            "an absurd border width must fall back, not emit a giant literal"
        );
        assert_eq!(
            host_input_border_expr(&props(&[("border-width", "1e300px")])),
            None
        );

        // the ordinary values every part authors are untouched
        assert_eq!(parse_pixel_value("10px"), "10");
        assert_eq!(parse_pixel_value("0px"), "0");
        assert_eq!(parse_pixel_value("13"), "13");
        assert_eq!(parse_pixel_value("6.5px"), "6.5");
    }

    /// The CSS-wide keywords must be DROPPED, never guessed at. This is
    /// the #15141 failure mode: Compose and SwiftUI lower `inherit` to a
    /// transparent brush and paint invisible text. `css_color_to_dart`
    /// returning `None` is what makes dropping automatic here, so pin it.
    #[test]
    fn inherit_is_dropped_rather_than_invented() {
        assert_eq!(
            host_input_text_style_arg(&input_with_part("f"), &styles("f", "color: inherit")),
            None,
            "`inherit` must not become a colour"
        );
        // A `font-size` this emitter cannot read must be DROPPED, not
        // turned into `fontSize: 0`. Zero-size text compiles and renders
        // nothing -- the same silent-invisibility failure as a
        // transparent brush, reached by a different route.
        for bad in ["inherit", "90%", "0.9rem", "large", "1e300px", "-4px"] {
            assert_eq!(
                host_input_text_style_arg(
                    &input_with_part("f"),
                    &styles("f", &format!("font-size: {bad}"))
                ),
                None,
                "font-size: {bad} must be dropped, never become fontSize: 0"
            );
        }
        // a readable one still lowers
        assert_eq!(
            host_input_text_style_arg(&input_with_part("f"), &styles("f", "font-size: 13px"))
                .as_deref(),
            Some("TextStyle(fontSize: 13)")
        );

        let deco = host_input_decoration_arg(
            &input_with_part("f"),
            &styles("f", "background: transparent; font: inherit"),
            None,
        );
        assert_eq!(
            deco, None,
            "neither `transparent` nor the `font` shorthand should invent a value"
        );
    }
}

// =====================================================================
// #15160 -- a negative length never reaches generated Dart
//
// Flutter's `BorderSide` constructor is `assert(width >= 0.0)`. A
// negative authored width therefore produces Dart that TYPE-CHECKS and
// then THROWS the moment the widget builds, taking out that widget and
// everything above it in the tree. It is a runtime crash reachable from
// any stylesheet, not a rendering glitch.
//
// `per_edge_border_expr` had guarded its own path for a while; four other
// `Border.all` / `BorderSide` writers took their width from
// `parse_pixel_value` unguarded. The guard is central now.
//
// Audited before centralising: every property reaching `parse_pixel_value`
// is non-negative geometry (gap, padding, width, height, min-height,
// border-width, border-radius, font-size, stroke width), and CSS forbids a
// negative for each. No margin, inset or offset is lowered through it, so
// nothing that legitimately admits a negative loses one.
// =====================================================================
#[cfg(test)]
mod negative_length_tests {
    use super::*;

    /// #15225 -- `emit_styled_box` built its `BoxDecoration` from
    /// background, border and elevation and never looked at the radius, so
    /// a styled box was SQUARE on Flutter however it was authored. A
    /// NUMERIC radius was dropped here just as surely as a percentage one,
    /// which is why the same property visibly works elsewhere in the same
    /// file: `emit_container` handles it, and only one of the two writers
    /// had it.
    #[test]
    fn a_styled_box_carries_its_border_radius() {
        fn prop(name: &str, value: &str) -> StyleProp {
            StyleProp {
                name: name.to_string(),
                value: value.to_string(),
            }
        }
        let m = MosmodelComponent {
            component: "X".to_string(),
            slots: vec![],
            emits: vec![],
        };
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "Box".to_string(),
                part_name: Some("dot".to_string()),
                props: vec![],
                children: vec![],
            },
        };
        let style = StyleDef {
            component_name: "X".to_string(),
            parts: vec![PartStyle {
                name: "dot".to_string(),
                base: vec![
                    prop("width", "6"),
                    prop("height", "6"),
                    prop("background", "#6fb489"),
                    prop("border-radius", "3"),
                ],
                transitions: vec![],
                states: vec![],
            }],
        };
        let out = from_pipeline(&m, &l, &style).expect("emits").output;
        assert!(
            out.contains("borderRadius: BorderRadius.circular(3)"),
            "the styled box must carry its radius: {out}"
        );
        // An unreadable radius is dropped rather than becoming 0, since a 0
        // radius is a square -- the very bug being fixed. Asserted on the
        // VALIDATOR, because asserting `!out.contains("circular(0)")` on the
        // emitted text cannot fail under any implementation of the line
        // above: `strict_pixel_length("50%")` returns None, so `Some(0.0)`
        // is unreachable and the assertion reads as coverage it never had.
        assert_eq!(strict_pixel_length("50%"), None);
        assert_eq!(strict_pixel_length("auto"), None);
        let mut unresolved = style.clone();
        unresolved.parts[0].base.pop();
        unresolved.parts[0].base.push(prop("border-radius", "50%"));
        let out2 = from_pipeline(&m, &l, &unresolved).expect("emits").output;
        assert!(
            !out2.contains("borderRadius"),
            "an unresolved percentage must emit no radius at all: {out2}"
        );

        // A radius is never placed on the SAME decoration as a per-edge
        // border. Flutter throws for that combination, so the safe lowering
        // keeps the border on the inner Container and clips it outside.
        let mut per_edge = style.clone();
        per_edge.parts[0].base.extend([
            prop("border-top-width", "1"),
            prop("border-top-color", "#ff0000"),
            prop("border-bottom-width", "2"),
            prop("border-bottom-color", "#00ff00"),
        ]);
        let out3 = from_pipeline(&m, &l, &per_edge).expect("emits").output;
        assert!(
            out3.contains("border: Border("),
            "the fixture should still produce a per-edge border: {out3}"
        );
        assert!(
            out3.contains("ClipRRect(") && out3.contains("borderRadius: BorderRadius.circular(3)"),
            "a per-edge border must carry its radius on a separate clip: {out3}"
        );
    }

    #[test]
    fn a_negative_length_falls_back_rather_than_reaching_dart() {
        for bad in ["-1px", "-0.5px", "-5", "-1e300px"] {
            assert_eq!(
                parse_pixel_value(bad),
                "0",
                "`{bad}` must not survive into generated Dart"
            );
        }
        // NEGATIVE ZERO. `-0.0 >= 0.0` is true in IEEE, and Rust prints
        // it as `-0`. Dart reads that as `-0.0`, which does satisfy
        // `assert(width >= 0.0)` -- so it is not a crash -- but it puts a
        // `width: -` into generated source from a legal input, falsifying
        // the invariant the emit test below asserts.
        assert_eq!(parse_pixel_value("-0px"), "0");
        assert_eq!(parse_pixel_value("-0.0"), "0");
        assert!(!parse_pixel_value("-0px").starts_with('-'));

        // ordinary values are untouched
        assert_eq!(parse_pixel_value("0px"), "0");
        assert_eq!(parse_pixel_value("13px"), "13");
        assert_eq!(parse_pixel_value("6.5"), "6.5");
    }

    /// End to end through a real emit: a part authoring a negative border
    /// width must not put `width: -N` anywhere in the generated file. This
    /// covers the `Border.all` writers that a unit test on the helper
    /// would miss.
    #[test]
    fn no_emitted_border_side_carries_a_negative_width() {
        fn prop(name: &str, value: &str) -> StyleProp {
            StyleProp {
                name: name.to_string(),
                value: value.to_string(),
            }
        }
        let m = MosmodelComponent {
            component: "X".to_string(),
            slots: vec![],
            emits: vec![],
        };
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "Box".to_string(),
                part_name: Some("panel".to_string()),
                props: vec![],
                children: vec![],
            },
        };
        let style = StyleDef {
            component_name: "X".to_string(),
            parts: vec![PartStyle {
                name: "panel".to_string(),
                base: vec![
                    prop("border-width", "-5px"),
                    prop("border-color", "#ff0000"),
                    prop("padding", "-3px"),
                ],
                transitions: vec![],
                states: vec![],
            }],
        };
        let out = from_pipeline(&m, &l, &style).expect("emits").output;
        assert!(
            !out.contains("width: -"),
            "a negative width reached BorderSide, which asserts at build: {out}"
        );
        // Assert what this path ACTUALLY emits, so the assertion cannot read
        // as coverage it does not provide. The form changed with #15249:
        // the styled-box path used to write
        // `EdgeInsets.symmetric(horizontal: N)` -- which silently dropped the
        // vertical axis -- and now resolves all four edges, so a uniform
        // `-3px` clamps to `EdgeInsets.all(0)`. The POINT of the test is
        // unchanged: a negative length must not reach the emitted argument.
        assert!(
            out.contains("EdgeInsets.all(0)"),
            "the negative padding should have clamped to 0 on this path: {out}"
        );
        assert!(
            !out.contains(": -"),
            "no negative value may reach any emitted argument: {out}"
        );
        // and the border is still drawn, at the clamped width
        assert!(
            out.contains("width: 0"),
            "the border should fall back to 0, not vanish: {out}"
        );
    }

    /// `strict_pixel_length` feeds the same kind of unquoted sink and had
    /// the same negative-zero leak as its sibling: `border: -0px solid
    /// #ff0000` emitted `width: -0`, and `font-size: -0px` emitted
    /// `fontSize: -0`. Legal input, legal Dart, but it falsifies the
    /// "no `-` in an emitted length" invariant these tests exist to state.
    #[test]
    fn the_strict_parse_does_not_leak_negative_zero() {
        assert_eq!(strict_pixel_length("-0px"), Some(0.0));
        assert_eq!(strict_pixel_length("-0.0"), Some(0.0));
        assert!(!format!("{}", strict_pixel_length("-0px").unwrap()).starts_with('-'));
        // through the real sinks
        let mut border_props = HashMap::new();
        border_props.insert("border".to_string(), "-0px solid #ff0000".to_string());
        let got = host_input_border_expr(&border_props);
        assert!(
            got.as_deref().is_none_or(|g| !g.contains("width: -")),
            "got: {got:?}"
        );

        let node = LayoutNode {
            tag: "HostInput".to_string(),
            part_name: Some("f".to_string()),
            props: vec![],
            children: vec![],
        };
        let mut part_styles = HashMap::new();
        part_styles.insert("f".to_string(), "font-size: -0px".to_string());
        let style = host_input_text_style_arg(&node, &part_styles);
        assert!(
            style.as_deref().is_none_or(|s| !s.contains("-0")),
            "got: {style:?}"
        );
    }

    /// `part_max_width` VALIDATED the parse and EMITTED the authored text,
    /// so its guard proved nothing about what shipped. Rust's float
    /// grammar accepts a leading `+`, and Dart has no unary `+` on a
    /// literal -- so `max-width: +760px` passed validation and emitted
    /// `maxWidth: +760`, a hard compile error from one authored value.
    #[test]
    fn max_width_emits_the_parsed_value_not_the_authored_text() {
        fn max_width_node(value: &str) -> Option<String> {
            let node = LayoutNode {
                tag: "Box".to_string(),
                part_name: Some("p".to_string()),
                props: vec![],
                children: vec![],
            };
            let mut m = HashMap::new();
            m.insert("p".to_string(), format!("max-width: {value}"));
            part_max_width(&node, &m)
        }
        assert_eq!(max_width_node("+760px").as_deref(), Some("760"));
        assert_eq!(max_width_node("760px").as_deref(), Some("760"));
        assert_eq!(max_width_node(" 760 px ").as_deref(), Some("760"));
        // absurd magnitudes are rejected rather than emitted as a
        // 22-digit literal Dart refuses to compile
        assert_eq!(max_width_node("9999999999999999999999px"), None);
        assert_eq!(max_width_node("1e300px"), None);
        // and the pre-existing rejections still hold
        assert_eq!(max_width_node("0px"), None);
        assert_eq!(max_width_node("-5px"), None);
        assert_eq!(max_width_node("100%"), None);
    }

    /// A negative on a `Row`/`Column`/`Stack` size wrapper must DROP the
    /// width, not clamp it to 0.
    ///
    /// `fixed_pixel_length` exists because `parse_pixel_value`'s `0`
    /// fallback collapses the subtree into a zero-width box -- a real
    /// regression its doc comment records catching in a `flutter test`
    /// render. Centralising the negative guard made that reachable again:
    /// `width: -5px` went from `SizedBox(width: -5)`, which trips
    /// Flutter's `debugAssertIsValid` LOUDLY, to `SizedBox(width: 0)`,
    /// which silently eats the subtree. Loud beats silent, and dropping
    /// beats both.
    #[test]
    fn a_negative_size_wrapper_length_is_dropped_not_clamped() {
        assert_eq!(fixed_pixel_length("-5px"), None);
        assert_eq!(fixed_pixel_length("-0.5"), None);
        // the reason it already returned None for a relative length
        assert_eq!(fixed_pixel_length("100%"), None);
        // and a real length still applies
        assert_eq!(fixed_pixel_length("120px").as_deref(), Some("120"));
        assert_eq!(fixed_pixel_length("0px").as_deref(), Some("0"));
    }

    /// A negative PER-EDGE width is skipped entirely rather than clamped,
    /// so the shorthand can cascade in. That is a different answer from
    /// the central `0` fallback, and it is deliberate -- pinning it here
    /// because the check has to read the AUTHORED text: once
    /// `parse_pixel_value` rejects negatives, a check on its output can
    /// never fire, and the edge would be silently emitted at width 0.
    #[test]
    fn a_negative_per_edge_width_skips_the_edge_rather_than_clamping() {
        let mut m = HashMap::new();
        m.insert("border-bottom-width".to_string(), "-1px".to_string());
        assert_eq!(per_edge_border_expr(&m), None);

        // with a positive sibling, only the good edge survives
        let mut m2 = HashMap::new();
        m2.insert("border-bottom-width".to_string(), "-1px".to_string());
        m2.insert("border-top-width".to_string(), "2px".to_string());
        m2.insert("border-color".to_string(), "#ABCDEF".to_string());
        let got = per_edge_border_expr(&m2).expect("the top edge survives");
        assert!(got.contains("top: BorderSide"), "got: {got}");
        assert!(
            !got.contains("bottom:"),
            "the negative edge must be skipped: {got}"
        );
        assert!(!got.contains("width: -"), "got: {got}");

        // a negative SHORTHAND must not cascade a negative into an edge
        let mut m3 = HashMap::new();
        m3.insert("border-width".to_string(), "-4px".to_string());
        m3.insert("border-top-color".to_string(), "#ABCDEF".to_string());
        let got3 = per_edge_border_expr(&m3);
        assert!(
            got3.as_deref().is_none_or(|g| !g.contains("width: -")),
            "got: {got3:?}"
        );
    }
}

// =====================================================================
// #15213 -- a relative length must not collapse a subtree to zero
//
// `fixed_pixel_length` exists because `parse_pixel_value`'s "unreadable
// -> 0" fallback turns a size into a zero-size box and eats whatever is
// inside it. It declined `%` and (since #15160) negatives, and let every
// other relative form through to that exact fallback.
//
// Measured on the products, three subtrees were collapsed:
//
//   visicalc  Column [workbook]  height: 100vh  -> Container(height: 0)
//             ...which is the ROOT, so the whole app rendered as nothing
//   task-app  two calendar cells  width: 100%   -> Container(width: 0)
//
// The corpus authors 86 relative lengths, so the rest reach writers that
// already decline; these three reached ones that did not.
// =====================================================================
#[cfg(test)]
mod relative_length_tests {
    use super::*;

    /// Every relative form declines. A positive test, so a unit nobody has
    /// thought of yet declines by default rather than collapsing a subtree.
    #[test]
    fn a_relative_length_is_declined_not_zeroed() {
        for relative in [
            "100vh",
            "100vw",
            "60vh",
            "max-content",
            "min-content",
            "auto",
            "fit-content",
            "12rem",
            "1.5em",
            "calc(100% - 10px)",
            "100%",
            "-5px",
        ] {
            assert_eq!(
                fixed_pixel_length(relative),
                None,
                "`{relative}` must decline, not become a zero-size box"
            );
        }
    }

    /// Plain pixel lengths still apply.
    #[test]
    fn a_plain_length_still_applies() {
        assert_eq!(fixed_pixel_length("240").as_deref(), Some("240"));
        assert_eq!(fixed_pixel_length("240px").as_deref(), Some("240"));
        assert_eq!(fixed_pixel_length("6.5px").as_deref(), Some("6.5"));
        assert_eq!(fixed_pixel_length("0").as_deref(), Some("0"));
    }

    /// End to end: the shape that collapsed VisiCalc's entire app. A
    /// declining size must emit NO size argument -- not a zero one.
    #[test]
    fn a_container_with_a_viewport_height_emits_no_height() {
        fn prop(name: &str, value: &str) -> StyleProp {
            StyleProp {
                name: name.to_string(),
                value: value.to_string(),
            }
        }
        let m = MosmodelComponent {
            component: "X".to_string(),
            slots: vec![],
            emits: vec![],
        };
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "Column".to_string(),
                part_name: Some("workbook".to_string()),
                props: vec![],
                children: vec![],
            },
        };
        let style = StyleDef {
            component_name: "X".to_string(),
            parts: vec![PartStyle {
                name: "workbook".to_string(),
                base: vec![
                    prop("height", "100vh"),
                    prop("background", "#14221e"),
                    prop("padding", "24px"),
                ],
                transitions: vec![],
                states: vec![],
            }],
        };
        let out = from_pipeline(&m, &l, &style).expect("emits").output;
        assert!(
            !out.contains("height: 0"),
            "a viewport height must not collapse the root: {out}"
        );
        // the rest of the part still applies
        assert!(out.contains("EdgeInsets.all(24)"), "{out}");
    }

    /// The charset gate is not a parse, so shapes that pass it can still
    /// fail to parse. Delegating those to `parse_pixel_value` answered `0`
    /// -- the very collapse this function exists to prevent, through a
    /// narrower door.
    #[test]
    fn a_shape_that_passes_the_charset_but_not_the_parse_still_declines() {
        for malformed in ["1-2", "1.2.3", ".", "-", "2-3px", "5.5.5px", "1--2"] {
            assert_eq!(
                fixed_pixel_length(malformed),
                None,
                "`{malformed}` must decline, not become a zero-size box"
            );
        }
        // `100 px` is accepted leniently as 100 -- the inner trim reaches a
        // clean number. Not valid CSS, but the answer is a real size rather
        // than a collapse, which is what this guard is about.
        assert_eq!(fixed_pixel_length("100 px").as_deref(), Some("100"));
    }

    /// `style_prop_to_container_arg` declines too. This path is unreachable
    /// from `emit_container` today -- `part_has_decoration` returns true
    /// whenever a `width` or `height` key is present, so the lightweight
    /// path is never taken for a sized part -- so this is defence in depth,
    /// pinned rather than shipped as if it were a live fix.
    #[test]
    fn the_lightweight_container_arg_path_declines_too() {
        assert_eq!(style_prop_to_container_arg("width: 100vh"), None);
        assert_eq!(style_prop_to_container_arg("height: max-content"), None);
        assert_eq!(
            style_prop_to_container_arg("width: 240px").as_deref(),
            Some("width: 240")
        );
    }

    /// The styled box's HEIGHT arm, which the percentage-width test above
    /// does not reach.
    #[test]
    fn a_styled_box_with_a_viewport_height_emits_no_height() {
        fn prop(name: &str, value: &str) -> StyleProp {
            StyleProp {
                name: name.to_string(),
                value: value.to_string(),
            }
        }
        let m = MosmodelComponent {
            component: "X".to_string(),
            slots: vec![],
            emits: vec![],
        };
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "Box".to_string(),
                part_name: Some("cell".to_string()),
                props: vec![],
                children: vec![],
            },
        };
        let style = StyleDef {
            component_name: "X".to_string(),
            parts: vec![PartStyle {
                name: "cell".to_string(),
                base: vec![prop("height", "100vh"), prop("background", "#123456")],
                transitions: vec![],
                states: vec![],
            }],
        };
        let out = from_pipeline(&m, &l, &style).expect("emits").output;
        assert!(
            !out.contains("height: 0"),
            "a viewport height must not collapse the box: {out}"
        );
        assert!(out.contains("0xFF123456"), "{out}");
    }

    /// The same for a styled box, which reached the lossy parse by a
    /// different route -- `width: 100%` on a calendar cell.
    #[test]
    fn a_styled_box_with_a_percentage_width_emits_no_width() {
        fn prop(name: &str, value: &str) -> StyleProp {
            StyleProp {
                name: name.to_string(),
                value: value.to_string(),
            }
        }
        let m = MosmodelComponent {
            component: "X".to_string(),
            slots: vec![],
            emits: vec![],
        };
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "Box".to_string(),
                part_name: Some("cell".to_string()),
                props: vec![],
                children: vec![],
            },
        };
        let style = StyleDef {
            component_name: "X".to_string(),
            parts: vec![PartStyle {
                name: "cell".to_string(),
                base: vec![prop("width", "100%"), prop("background", "#123456")],
                transitions: vec![],
                states: vec![],
            }],
        };
        let out = from_pipeline(&m, &l, &style).expect("emits").output;
        assert!(
            !out.contains("width: 0"),
            "a percentage width must not collapse the box: {out}"
        );
        assert!(
            out.contains("0xFF123456"),
            "the background still applies: {out}"
        );
    }
}

/// UI48 §7.9 (ENV2/ENV3 on Flutter): a layout variant compiles beside the
/// default, and a shell with variants selects one at run time.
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
            "component Card { slot label : text ; emit onTap ; }",
            "layout Card { Column [ root ] { Text [ heading ] ( content : slot: label ) \
             HostButton [ tap ] ( label : \"Tap\" , onClick : emit: onTap ) } }",
        )
    }

    fn touch() -> LayoutChoice {
        LayoutChoice {
            variant: "touch".to_string(),
            conditions: vec![("pointer".to_string(), "coarse".to_string())],
        }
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
    fn variant_widget_names_are_pascal_case_and_refuse_unusable_names() {
        assert_eq!(
            variant_widget_name("EngramApp", "touch").as_deref(),
            Some("EngramAppTouch")
        );
        assert_eq!(
            variant_widget_name("Card", "task-list").as_deref(),
            Some("CardTaskList")
        );
        assert_eq!(
            variant_widget_name("Card", "big_screen").as_deref(),
            Some("CardBigScreen")
        );
        assert_eq!(variant_widget_name("Card", "x2").as_deref(), Some("CardX2"));
        for bad in ["", "-", "_", "a--b", "a-", "a b", "a.b", "a$b", "é"] {
            assert_eq!(variant_widget_name("Card", bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_variant_names_its_own_widget_and_reuses_the_default_interface() {
        let (model, layout, style) = card();
        let default = from_pipeline(&model, &layout, &style).unwrap().output;
        let variant = from_pipeline_variant(&model, &layout, &style, "touch")
            .unwrap()
            .output;

        // The default declares the interface and the widget, as it always has.
        assert!(default.contains("sealed class CardEvent {"), "{default}");
        assert!(
            default.contains("class CardEventTap extends CardEvent {"),
            "{default}"
        );
        assert!(
            default.contains("\nclass Card extends StatelessWidget {\n"),
            "{default}"
        );
        assert!(!default.contains("import 'Card.dart';"), "{default}");

        // The variant declares only its widget, under its own name ...
        assert!(
            variant.contains("\nclass CardTouch extends StatelessWidget {\n"),
            "{variant}"
        );
        assert!(
            variant.contains("\n  const CardTouch({\n    super.key,\n"),
            "{variant}"
        );
        assert!(!variant.contains("class Card extends"), "{variant}");
        assert!(!variant.contains("const Card({"), "{variant}");
        // ... none of the interface ...
        assert!(!variant.contains("class CardEvent"), "{variant}");
        assert!(!variant.contains("sealed class"), "{variant}");
        // ... which it imports from the default and uses as its own.
        assert!(variant.contains("\nimport 'Card.dart';\n"), "{variant}");
        assert!(
            variant.contains("  final void Function(CardEvent) dispatch;\n"),
            "{variant}"
        );
        assert!(variant.contains("dispatch(CardEventTap())"), "{variant}");
        // The same constructor arguments, so a shell can build either.
        let arguments = |source: &str, widget: &str| {
            let start = source.find(&format!("  const {widget}({{")).unwrap();
            let end = source[start..].find("  });").unwrap() + start;
            source[start..end].replacen(widget, "W", 1)
        };
        assert_eq!(
            arguments(&default, "Card"),
            arguments(&variant, "CardTouch")
        );
    }

    #[test]
    fn an_unusable_or_colliding_variant_name_is_an_error() {
        let (model, layout, style) = card();
        assert!(from_pipeline_variant(&model, &layout, &style, "a b").is_err());
        // `CardEventTap` is the `onTap` event the imported default declares.
        let error = from_pipeline_variant(&model, &layout, &style, "event-tap").unwrap_err();
        assert!(error.to_string().contains("CardEventTap"), "{error}");
        // `event` alone would name the sealed base class itself.
        assert!(from_pipeline_variant(&model, &layout, &style, "event").is_err());
    }

    #[test]
    fn a_shell_with_variants_imports_them_and_switches_on_the_selector() {
        for require_runtime in [false, true] {
            let main = project(require_runtime, vec![touch()]).main_dart;
            assert!(
                main.contains("import 'Card.dart';\nimport 'Card.touch.dart';\n"),
                "{main}"
            );
            // The root is built below MaterialApp's MediaQuery, from the same
            // aspects the ENV4 report reads, through the host's reducer.
            assert!(
                main.contains("Builder(builder: _mosaicLayoutRoot)"),
                "{main}"
            );
            assert!(main.contains("  Widget _mosaicLayoutRoot(BuildContext context) {\n"));
            assert!(main.contains(
                "    final size = MediaQuery.sizeOf(context);\n    final environment = MosaicHost.environmentReport(\n      size.width,\n      size.height,\n      MediaQuery.platformBrightnessOf(context) == Brightness.dark,\n      reduceMotion: MediaQuery.disableAnimationsOf(context),\n    );\n"
            ));
            assert!(main.contains("    switch (mosaicLayoutVariant(environment)) {\n"));
            assert!(
                main.contains("      case 'touch':\n        return CardTouch(\n"),
                "{main}"
            );
            assert!(
                main.contains("      default:\n        return Card(\n"),
                "{main}"
            );
            // Both roots get the same props and dispatch through the host.
            assert_eq!(main.matches("\n            label: ").count(), 2, "{main}");
            assert_eq!(
                main.matches("handleEvent(event.mosaicEnvelope)").count(),
                2,
                "{main}"
            );
            // The rules as data, in order, and select_variant's semantics.
            assert!(main.contains(
                "const List<(String, Map<String, String>)> mosaicLayoutRules =\n    <(String, Map<String, String>)>[\n  ('touch', <String, String>{'pointer': 'coarse'}),\n];\n"
            ), "{main}");
            assert!(main.contains("String? mosaicLayoutVariant(Map<String, String> environment) {"));
            assert!(main.contains("environment[condition.key] == condition.value"));
            assert!(main.contains("      return variant;\n"));
            assert!(main.contains("  return null;\n}\n"));
            // Only the strict shell reports (ENV4); a sample shell has no
            // runtime to tell, so it chooses and reports to nobody.
            assert_eq!(
                main.contains("builder: _observeEnvironment"),
                require_runtime,
                "{main}"
            );
        }
    }

    #[test]
    fn rules_keep_their_order_and_an_unconditional_rule_always_holds() {
        let main = project(
            false,
            vec![
                LayoutChoice {
                    variant: "compact".to_string(),
                    conditions: vec![
                        ("sizeClass".to_string(), "compact".to_string()),
                        ("orientation".to_string(), "portrait".to_string()),
                    ],
                },
                LayoutChoice {
                    variant: "wide".to_string(),
                    conditions: vec![],
                },
            ],
        )
        .main_dart;
        assert!(main.contains(
            "  ('compact', <String, String>{'sizeClass': 'compact', 'orientation': 'portrait'}),\n  ('wide', <String, String>{}),\n"
        ), "{main}");
        let compact = main.find("case 'compact':").unwrap();
        let wide = main.find("case 'wide':").unwrap();
        assert!(compact < wide);
        assert!(main.contains("import 'Card.compact.dart';\nimport 'Card.wide.dart';\n"));
    }

    /// The sample shell's placeholder host answers `environmentReport` once
    /// a shell selects from it; without variants it stays as it was.
    #[test]
    fn the_placeholder_host_answers_the_selector() {
        let host = project(false, vec![touch()]).mosaic_host_dart;
        assert!(
            host.contains("  static Map<String, String> environmentReport(\n"),
            "{host}"
        );
        assert!(!host.contains("reportEnvironment"), "{host}");
        assert!(!host.contains("loadRequired"), "{host}");
        assert!(!project(false, vec![])
            .mosaic_host_dart
            .contains("environmentReport"));
        // The strict placeholder is unchanged by variants.
        assert_eq!(
            project(true, vec![touch()]).mosaic_host_dart,
            project(true, vec![]).mosaic_host_dart
        );
    }

    #[test]
    fn a_layout_choice_that_cannot_be_written_into_dart_is_refused() {
        let (model, layout, style) = card();
        let refused = |choices: Vec<LayoutChoice>| {
            let options = EmitOptions {
                emit_project: true,
                layout_variants: choices,
                ..EmitOptions::default()
            };
            from_pipeline_with_options(&model, &layout, &style, &options).is_err()
        };
        let choice = |variant: &str, axis: &str, value: &str| LayoutChoice {
            variant: variant.to_string(),
            conditions: vec![(axis.to_string(), value.to_string())],
        };
        assert!(!refused(vec![choice("touch", "pointer", "coarse")]));
        assert!(refused(vec![choice("a'b", "pointer", "coarse")]));
        assert!(
            refused(vec![choice("touch", "size-class", "compact")]),
            "a manifest key, not a wire name"
        );
        assert!(refused(vec![choice("touch", "pointer", "co'arse")]));
        assert!(refused(vec![choice("touch", "pointer", "$x")]));
        assert!(refused(vec![choice("touch", "pointer", "")]));
        assert!(
            refused(vec![touch(), touch()]),
            "a variant chosen twice would repeat a `case`"
        );
        // Two strings, one widget class: `CardTouch`, `CardTaskList`.
        let bare = |variant: &str| LayoutChoice {
            variant: variant.to_string(),
            conditions: vec![],
        };
        assert!(refused(vec![touch(), choice("Touch", "pointer", "coarse")]));
        assert!(refused(vec![bare("task-list"), bare("task_list")]));
        assert!(!refused(vec![bare("task-list"), bare("tasks")]));
    }

    /// A variant's widget may not take a name the shell's own files
    /// declare: `main.dart` imports them beside the variant.
    #[test]
    fn a_variant_may_not_take_a_shell_name() {
        let (model, layout, style) = compile(
            "component Mosaic { slot label : text ; }",
            "layout Mosaic { Text [ root ] ( content : slot: label ) }",
        );
        for variant in ["host", "app", "host-loader", "platform-router"] {
            let error = from_pipeline_variant(&model, &layout, &style, variant).unwrap_err();
            assert!(
                error.to_string().contains("Flutter shell"),
                "{variant}: {error}"
            );
            let options = EmitOptions {
                emit_project: true,
                layout_variants: vec![LayoutChoice {
                    variant: variant.to_string(),
                    conditions: vec![],
                }],
                ..EmitOptions::default()
            };
            assert!(
                from_pipeline_with_options(&model, &layout, &style, &options).is_err(),
                "{variant}"
            );
        }
        assert!(from_pipeline_variant(&model, &layout, &style, "touch").is_ok());
    }

    /// Every PascalCase top-level name either generated `main.dart`
    /// declares is reserved, so a new public class there cannot silently
    /// become a name a variant may take.
    #[test]
    fn every_public_shell_class_is_reserved() {
        for require_runtime in [false, true] {
            let main = project(require_runtime, vec![touch()]).main_dart;
            for line in main.lines() {
                let declared = ["class ", "typedef ", "enum ", "mixin "]
                    .iter()
                    .find_map(|keyword| line.strip_prefix(keyword));
                let Some(rest) = declared else { continue };
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                if name.starts_with(|c: char| c.is_ascii_uppercase()) {
                    assert!(SHELL_RESERVED_NAMES.contains(&name.as_str()), "{name}");
                }
            }
        }
    }

    /// A package without variants gets exactly the shell it always had: take
    /// the variant shell, remove what ENV3 adds, and the two are equal byte
    /// for byte -- so variants add only the selector, and the empty case adds
    /// nothing. (What is removed is pinned by the tests above.)
    #[test]
    fn without_variants_the_shell_is_the_variant_shell_minus_the_selector() {
        for require_runtime in [false, true] {
            let plain = project(require_runtime, vec![]).main_dart;
            let chosen = project(require_runtime, vec![touch()]).main_dart;
            assert!(!plain.contains("mosaicLayout"), "{plain}");
            assert!(!plain.contains("Card.touch"), "{plain}");

            let method_start = chosen
                .find("  // UI48 ENV3 (§7.9): the layout the window's")
                .unwrap();
            let method_end = chosen[method_start..].find("\n  }\n\n").unwrap() + method_start + 6;
            // The default root, exactly as the method builds it.
            let method = &chosen[method_start..method_end];
            let default_start =
                method.find("        return Card(\n").unwrap() + "        return ".len();
            let default_end = method[default_start..].find(";\n    }").unwrap() + default_start;
            let default_root = &method[default_start..default_end];
            let selector_start = chosen
                .find("/// Which layout variant the window's environment")
                .unwrap();
            let selector_end = chosen[selector_start..]
                .find("  return null;\n}\n\n")
                .unwrap()
                + selector_start
                + "  return null;\n}\n\n".len();

            let mut stripped = String::new();
            stripped.push_str(&chosen[..method_start]);
            stripped.push_str(&chosen[method_end..selector_start]);
            stripped.push_str(&chosen[selector_end..]);
            let stripped = stripped
                .replacen("import 'Card.touch.dart';\n", "", 1)
                .replacen("Builder(builder: _mosaicLayoutRoot)", default_root, 1);
            assert_eq!(stripped, plain, "require_runtime = {require_runtime}");
        }
    }
}

/// A text field one container below a Row is still a text field in a Row.
///
/// Flutter measures a non-flex Row child with an unbounded max width, and a
/// `TextField` asserts on one ("An InputDecorator, which is typically created
/// by a TextField, cannot have an unbounded width"). NoteEditor's
/// `Row [ editor-body ] { Column { ... } Box { Text, HostInput, ... } }` threw
/// 27 layout assertions when first pumped, and took Engram's Add, Browse and
/// Options screens with it, because only a DIRECT Row `HostInput` was given
/// its `Expanded`.
/// These tests pin the shape of the wrapper `emit_paired_children` now adds;
/// the `row-child-input` fixture's widget test proves it lays out.
#[cfg(test)]
mod row_child_input_bound_tests {
    use super::*;

    fn emit(mll: &str, msl: &str) -> String {
        let model = mosmodel_compiler::compile(
            "component Editor { slot body : text ; slot label : text ; emit onEdit (value : text) ; }",
        )
        .expect("mil");
        let layout = moslayout_compiler::compile(mll, Some(&model.descriptor_json)).expect("mll");
        let style = mosstyle_compiler::compile(msl, Some(&layout.part_map_json))
            .expect("msl")
            .def;
        from_pipeline(&model.component, &layout.def, &style)
            .expect("emit")
            .output
    }

    /// The NoteEditor shape: the field's `Box` takes the Row's remaining width
    /// through one `Expanded`, and the input-free sibling is left intrinsic.
    #[test]
    fn a_row_child_holding_an_input_is_expanded() {
        let out = emit(
            "layout Editor { Row [ body ] { \
               Column [ list ] { Text [ list-label ] ( content : slot: label ) } \
               Box [ focused ] { \
                 Text [ field-label ] ( content : slot: label ) \
                 HostInput [ field ] ( value : slot: body , onChange : emit: onEdit ) \
               } } }",
            "style Editor { part focused { padding : 2 ; } }",
        );
        assert_eq!(out.matches("Expanded(").count(), 1, "{out}");
        let expanded = out.find("Expanded(child:").expect("an Expanded wrapper");
        let list = out.find("Text(label").expect("the list label");
        let field = out.find("TextField(").expect("the field");
        assert!(
            list < expanded && expanded < field,
            "the Expanded must wrap the field's Box, not its sibling:\n{out}"
        );
    }

    /// `HostNumberInput` is a `TextField` too, with the same assertion. This is
    /// DeckOptionsPanel's `Row [ deck-option-limits ]`, mounted by Engram.
    #[test]
    fn a_row_child_holding_a_number_input_is_expanded() {
        let out = emit(
            "layout Editor { Row [ limits ] { \
               Column [ new-cards ] { \
                 Text [ new-cards-label ] ( content : slot: label ) \
                 HostNumberInput [ new-cards-input ] ( placeholder : \"20\" ) } \
               Column [ reviews ] { \
                 Text [ reviews-label ] ( content : slot: label ) \
                 HostNumberInput [ reviews-input ] ( placeholder : \"200\" ) } } }",
            "style Editor { }",
        );
        assert_eq!(out.matches("Expanded(child:").count(), 2, "{out}");
    }

    /// A direct Row field keeps its own fallback `Expanded`; the new rule must
    /// not add a second one around it.
    #[test]
    fn a_direct_row_input_is_wrapped_once() {
        let out = emit(
            "layout Editor { Row [ body ] { \
               Text [ field-label ] ( content : slot: label ) \
               HostInput [ field ] ( value : slot: body ) } }",
            "style Editor { }",
        );
        assert_eq!(out.matches("Expanded(").count(), 1, "{out}");
    }

    /// A fixed width is a bound of its own, so the column stays the width it
    /// asked for instead of stretching across the row.
    #[test]
    fn a_fixed_width_child_is_not_expanded() {
        let out = emit(
            "layout Editor { Row [ body ] { \
               Box [ cell ] { HostInput [ field ] ( value : slot: body ) } } }",
            "style Editor { part cell { width : 160 ; } }",
        );
        assert!(!out.contains("Expanded("), "{out}");
    }

    /// A field inside a horizontal scroll view is unbounded whatever wraps the
    /// scroll view, so an `Expanded` there would only change the layout.
    #[test]
    fn a_horizontal_scroll_child_is_not_expanded() {
        let out = emit(
            "layout Editor { Row [ body ] { \
               HostScroll [ strip ] ( axis : horizontal ) { \
                 Box [ cell ] { HostInput [ field ] ( value : slot: body ) } } } }",
            "style Editor { part cell { width : 160 ; } }",
        );
        assert!(!out.contains("Expanded("), "{out}");
    }

    /// Bounding the outer child also re-bounds the Row inside it, so that
    /// Row's own child takes its `Expanded` too. Before, the inner Row was
    /// measured unbounded and could host no flex child at all.
    #[test]
    fn a_nested_row_is_rebounded_by_the_outer_expanded() {
        let out = emit(
            "layout Editor { Row [ body ] { \
               Box [ outer ] { Row [ inner ] { \
                 Box [ cell ] { HostInput [ field ] ( value : slot: body ) } } } } }",
            "style Editor { }",
        );
        assert_eq!(out.matches("Expanded(child:").count(), 2, "{out}");
    }

    /// A Row inside a horizontal scroll view is measured unbounded, so it
    /// cannot host `Expanded` at all: one there throws "RenderFlex children
    /// have non-zero flex but incoming width constraints are unbounded".
    /// The gate on `direct_row_accepts_flex` keeps the wrapper out.
    #[test]
    fn an_unbounded_row_gets_no_wrapper() {
        let out = emit(
            "layout Editor { HostScroll [ strip ] ( axis : horizontal ) { Row [ body ] { \
               Box [ cell ] { HostInput [ field ] ( value : slot: body ) } } } }",
            "style Editor { }",
        );
        assert!(!out.contains("Expanded("), "{out}");
    }
}

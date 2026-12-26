//! Jetpack Compose backend pipeline emitter.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write;

use moslayout_compiler::{LayoutDef, LayoutNode, LayoutProp, LayoutPropValue, ScrollAxis};
use mosmodel_compiler::{
    EmitDecl, EmitPayloadType, ListInnerType, MosmodelComponent, SlotDecl, SlotDefault, SlotType,
};
use mosstyle_compiler::{StyleDef, StyleProp};

/// Errors the Compose pipeline emitter can return.
#[derive(Debug)]
pub enum PipelineEmitError {
    /// The layout is for a different component than the interface (UI23 §6
    /// rule L2). Both names are already escaped and cut by
    /// [`moslayout_compiler::echo_mismatched_names`].
    ComponentNameMismatch {
        mosmodel: String,
        moslayout: String,
    },
    UnknownPrimitive(String),
    UnsafeSlotName(String),
    UnsafeEmitName(String),
    UnsupportedHostLink(String),
    UnsupportedHostDialog(String),
    InvalidTypography(String),
}

#[cfg(test)]
mod component_name_mismatch_tests {
    use super::*;

    fn emit(interface: &str, layout: &str) -> Result<PipelineEmitResult, PipelineEmitError> {
        let mut component = mosmodel_compiler::compile("component Card { }")
            .expect("interface compiles")
            .component;
        let mut def = moslayout_compiler::compile("layout Card { Box { } }", None)
            .expect("layout compiles")
            .def;
        component.component = interface.to_string();
        def.component_name = layout.to_string();
        let style = StyleDef {
            component_name: "Card".to_string(),
            parts: Vec::new(),
        };
        from_pipeline(&component, &def, &style)
    }

    #[test]
    fn a_layout_for_another_component_is_refused() {
        // The control: the same triple with the right name compiles.
        assert!(emit("Card", "Card").is_ok());

        let error = emit("Card", "Other").expect_err("mismatch must be refused");
        assert_eq!(
            error.to_string(),
            "component name mismatch: mosmodel says 'Card', moslayout says 'Other'"
        );
    }

    /// The mismatch is reported first, so a hostile name on either side never
    /// reaches the identifier check, whose message is not this one.
    #[test]
    fn the_mismatch_is_reported_before_any_other_fault() {
        for (interface, layout) in [("Ca rd\n", "Card"), ("Card", "Ca rd\n")] {
            let message = emit(interface, layout).expect_err("refused").to_string();
            assert!(
                message.starts_with("component name mismatch: "),
                "{message}"
            );
            assert!(!message.contains('\n'), "{message:?}");
        }
    }
}

#[cfg(test)]
mod letter_spacing_tests {
    use super::*;

    #[test]
    fn css_em_tracking_lowers_to_compose_text_units() {
        let props = vec![StyleProp {
            name: "letter-spacing".into(),
            value: "0.07em".into(),
        }];

        let style = compose_box_style(&props, &[], None, 0, None);

        assert_eq!(style.letter_spacing.as_deref(), Some("0.07.em"));
        assert!(style.dropped.is_empty(), "{:?}", style.dropped);
    }

    #[test]
    fn uppercase_text_transform_reaches_text_content() {
        let props = vec![StyleProp {
            name: "text-transform".into(),
            value: "uppercase".into(),
        }];
        let style = compose_box_style(&props, &[], None, 0, None);

        assert!(style.dropped.is_empty(), "{:?}", style.dropped);
        let text = cell_text_style(&TextStyleCtx::default(), &style);
        assert_eq!(
            text_call("label", Some(&text), None),
            "Text(text = (label).uppercase())"
        );

        let unsupported = vec![StyleProp {
            name: "text-transform".into(),
            value: "capitalize".into(),
        }];
        let style = compose_box_style(&unsupported, &[], None, 0, None);
        assert_eq!(
            style.dropped,
            vec![("text-transform".to_string(), "capitalize".to_string())]
        );
    }
}

impl std::fmt::Display for PipelineEmitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ComponentNameMismatch {
                mosmodel,
                moslayout,
            } => write!(
                f,
                "component name mismatch: mosmodel says '{mosmodel}', moslayout says '{moslayout}'"
            ),
            Self::InvalidTypography(reason) => write!(f, "invalid Compose typography: {reason}"),
            Self::UnknownPrimitive(t) => write!(
                f,
                "moslayout primitive '{t}' is not yet supported by the Compose emitter"
            ),
            Self::UnsafeSlotName(n) => write!(f, "unsafe slot name '{n}' (post conversion)"),
            Self::UnsafeEmitName(n) => write!(f, "unsafe emit name '{n}' (post conversion)"),
            Self::UnsupportedHostLink(reason) => {
                write!(f, "unsupported Compose HostLink contract: {reason}")
            }
            Self::UnsupportedHostDialog(reason) => {
                write!(f, "unsupported Compose HostDialog contract: {reason}")
            }
        }
    }
}

impl std::error::Error for PipelineEmitError {}

/// The result of a successful emission.
#[derive(Debug, Clone)]
pub struct PipelineEmitResult {
    pub output: String,
    pub component_name: String,
}

#[derive(Clone, Copy)]
struct ForPayloadScope<'a> {
    item: &'a str,
    index: Option<&'a str>,
}

/// Emit one Composable function for the three-file triple.
///
/// The `style` argument's `part` blocks are inlined as Jetpack Compose
/// `Modifier` chains attached to layout nodes whose `part_name`
/// matches.  See [`compose_box_style`] for the property→Modifier
/// table.  Slot-owned enum states and `state-when-X: ( expr )` node
/// predicates are folded into the chain as nested `if/else` expressions;
/// see [`collect_state_layers`] for the ordering and predicate-extraction
/// rules.  HostTable column-widths thread into
/// each cell's `.width(columnWidths[_kotlinIdx<idx>].dp)` via
/// [`TableContext`].
pub fn from_pipeline(
    component: &MosmodelComponent,
    layout: &LayoutDef,
    style: &StyleDef,
) -> Result<PipelineEmitResult, PipelineEmitError> {
    emit_component(component, layout, style, None)
}

/// The `@Composable` a layout **variant**'s root is named (UI48 §7.5, ENV2):
/// `EngramApp` + `touch` → `EngramAppTouch`, `task-list` → `TaskList`. The
/// same rule as SwiftUI's `<Component><Variant>View`; `None` for a variant
/// name that could not become part of a Kotlin identifier.
pub fn variant_composable_name(component: &str, variant: &str) -> Option<String> {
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
/// (UI48 §7.5, ENV2): the same composable under [`variant_composable_name`],
/// and none of the component's interface -- no `<C>Event` sealed class and
/// no `<C>Props` data classes. The interface is the same for every variant
/// (UI30 §2.2), the default layout's file declares it once, and this file's
/// composable takes and dispatches those same types. Everything else a
/// generated file declares at top level is `private`, which Kotlin scopes to
/// the file, so it may repeat.
pub fn from_pipeline_variant(
    interface: &MosmodelComponent,
    layout: &LayoutDef,
    style: &StyleDef,
    variant: &str,
) -> Result<PipelineEmitResult, PipelineEmitError> {
    emit_component(interface, layout, style, Some(variant))
}

fn emit_component(
    component: &MosmodelComponent,
    layout: &LayoutDef,
    style: &StyleDef,
    variant: Option<&str>,
) -> Result<PipelineEmitResult, PipelineEmitError> {
    // UI23 §6 rule L2: a layout written for another component is refused
    // before anything else looks at it. A misspelt or copy-pasted
    // `layout Name` must never compile against this interface (#23592).
    if component.component != layout.component_name {
        let (mosmodel, moslayout) = moslayout_compiler::echo_mismatched_names(
            &component.component,
            &layout.component_name,
        );
        return Err(PipelineEmitError::ComponentNameMismatch {
            mosmodel,
            moslayout,
        });
    }
    // #15464 -- `$` inside an Expr string literal is Kotlin interpolation.
    let layout = &layout_with_escaped_expr_strings(layout);
    validate_typography(&layout.root)?;
    let name = component.component.clone();
    // Defence in depth: validate the component name before we
    // interpolate it into Kotlin identifier positions (sealed class
    // name, function name, event union member, etc.).  The mosmodel
    // grammar already restricts component names to PascalCase ASCII,
    // but re-validating here protects against:
    //   - a grammar regression that admits surprising characters
    //   - a hand-built `MosmodelComponent` struct fed in by test or
    //     fuzz harness code with a hostile name
    validate_safe_identifier(&name).map_err(PipelineEmitError::UnsafeSlotName)?;
    let mut out = String::new();

    writeln!(
        out,
        "// Auto-generated by mosaic-emit-compose. Do not edit."
    )
    .unwrap();
    // `@file:OptIn` is NOT repeatable -- two of them is a Kotlin compile
    // error ("This annotation is not repeatable"), which is what a second
    // one for FlowRow produced on Trestle, the one product that needs both
    // (drag-and-drop AND the calendar's wrapping row). Collect the classes
    // and emit a single annotation.
    let mut opt_ins: Vec<&str> = Vec::new();
    let uses_wheel = layout_has_table_wheel_routing(&layout.root);
    if layout_contains_tag(&layout.root, "HostDraggable")
        || layout_contains_tag(&layout.root, "HostDropTarget")
        // UI73's `onPointerEvent` sits behind the SAME opt-in, so it joins
        // this condition rather than adding a second `@file:OptIn`, which
        // is not repeatable and does not compile (#14964).
        || uses_wheel
    {
        opt_ins.push("androidx.compose.ui.ExperimentalComposeUiApi::class");
    }
    // Built before the header because the opt-in and imports below depend
    // on whether any part authors `flex-wrap` (#14836).
    let mut part_styles = build_part_style_map(style, &component.slots);
    // UI59 -- resolve once, so every writer and the drop reporter agree.
    part_styles.resolve_width_guards(&layout.root);
    let part_styles = part_styles;
    // `FlowRow`/`FlowColumn` are behind ExperimentalLayoutApi. Added only
    // when something actually wraps, so a project that does not keeps a
    // byte-identical header.
    let uses_flow = layout_uses_flow_wrap(&layout.root, &part_styles);
    let uses_fill_fraction = layout_uses_fill_fraction(&layout.root, &part_styles);
    if uses_flow {
        opt_ins.push("androidx.compose.foundation.layout.ExperimentalLayoutApi::class");
    }
    let uses_navigation_split = layout_contains_tag(&layout.root, "HostNavigationSplit");
    if uses_navigation_split {
        opt_ins.push(
            "androidx.compose.material3.adaptive.navigationsuite.ExperimentalMaterial3AdaptiveNavigationSuiteApi::class",
        );
    }
    if !opt_ins.is_empty() {
        writeln!(out, "@file:OptIn({})", opt_ins.join(", ")).unwrap();
    }
    writeln!(out).unwrap();
    // We don't know the host's package; emit the standard
    // `androidx.compose.*` imports and leave a TODO for the host
    // to add its own package declaration.  In practice the host's
    // build script can prepend `package com.example.foo` before
    // wiring the file into the source set.
    // Build the part-style map ONCE per emission and thread it through
    // the layout walker.  Empty when the `.msl` declares no parts — the
    // no-op path, where every Modifier-chain lookup returns nothing and
    // emission proceeds identically to a styleless pipeline.
    let uses_host_link = layout_contains_tag(&layout.root, "HostLink");
    let uses_host_dialog = layout_contains_tag(&layout.root, "HostDialog");
    let uses_host_slider = layout_contains_tag(&layout.root, "HostSlider");
    let uses_auto_focus = layout_contains_keyword_prop(&layout.root, "auto-focus", "true");
    let uses_multiline_commit = layout_has_multiline_commit(&layout.root);
    let uses_native_table_semantics = layout_has_native_table_semantics(&layout.root);
    let uses_text_heading = layout_has_text_role(&layout.root, "heading");
    let uses_text_replacement_semantics = layout_has_text_replacement_semantics(&layout.root);
    let uses_icon = layout_contains_tag(&layout.root, "Icon");
    // #13176 — `HostProgressRing` reuses `CircularProgressIndicator`,
    // the same widget the `Icon(glyph: "spinner")` indeterminate case
    // already imports; widen that import gate rather than duplicating
    // an unconditional second import.
    let uses_progress_ring = layout_contains_tag(&layout.root, "HostProgressRing");
    let uses_scroll = layout_contains_tag(&layout.root, "HostScroll");
    let uses_drag = layout_contains_tag(&layout.root, "HostDraggable")
        || layout_contains_tag(&layout.root, "HostDropTarget");
    let uses_checkbox_indeterminate = layout_has_checkbox_indeterminate(&layout.root);
    let uses_button_selected = layout_has_button_selected(&layout.root);
    let uses_radio_group = layout_has_radio_group(&layout.root);
    // UI39 — `Path`'s `circle` kind reuses `.background`/`.border` with a
    // `CircleShape`; `line`/`curve` need a `Canvas` + Compose's own
    // `graphics.Path`/`Stroke` classes, gated separately so a
    // circle-only tree (the common case — the crescent moon) doesn't
    // pay for the Canvas imports it never uses.
    let uses_path = layout_contains_tag(&layout.root, "Path");
    let uses_path_canvas = uses_path && tree_needs_path_canvas(&layout.root);
    // UI41, #12028 item 1 — `elevation` is a style property, not a layout
    // tag, so it can't reuse `layout_contains_tag`; gate the `shadow`
    // import on whether any part's base props resolve to a real tier.
    let uses_elevation = style
        .parts
        .iter()
        .any(|part| part_elevation_tier(&part.base).is_some());

    writeln!(out, "import androidx.compose.foundation.background").unwrap();
    writeln!(out, "import androidx.compose.foundation.border").unwrap();
    if uses_path_canvas {
        writeln!(out, "import androidx.compose.foundation.Canvas").unwrap();
    }
    if uses_path {
        writeln!(out, "import androidx.compose.foundation.shape.CircleShape").unwrap();
    }
    if uses_drag {
        writeln!(
            out,
            "import androidx.compose.foundation.draganddrop.dragAndDropSource"
        )
        .unwrap();
        writeln!(
            out,
            "import androidx.compose.foundation.draganddrop.dragAndDropTarget"
        )
        .unwrap();
    }
    // Unconditional since #14843. It was inside the drag-and-drop block, so a
    // `HostTable` authoring `focusable: true` emitted `.focusable()` with no
    // import and the generated Kotlin did not compile -- the same shape as the
    // XAML `Not()` helper in #14793 and `fillMaxSize` in #14798. The emitter
    // tests were perfectly happy; only kotlinc caught it.
    writeln!(out, "import androidx.compose.foundation.focusable").unwrap();
    writeln!(out, "import androidx.compose.foundation.BasicTooltipBox").unwrap();
    writeln!(
        out,
        "import androidx.compose.foundation.ExperimentalFoundationApi"
    )
    .unwrap();
    writeln!(
        out,
        "import androidx.compose.foundation.rememberBasicTooltipState"
    )
    .unwrap();
    if uses_radio_group {
        writeln!(
            out,
            "import androidx.compose.foundation.selection.selectableGroup"
        )
        .unwrap();
    }
    writeln!(out, "import androidx.compose.foundation.layout.Box").unwrap();
    if uses_flow {
        writeln!(out, "import androidx.compose.foundation.layout.FlowColumn").unwrap();
        writeln!(out, "import androidx.compose.foundation.layout.FlowRow").unwrap();
    }
    if uses_fill_fraction {
        writeln!(out, "import androidx.compose.ui.layout.layout").unwrap();
    }
    if uses_wheel {
        writeln!(out, "import androidx.compose.runtime.mutableStateOf").unwrap();
        writeln!(out, "import androidx.compose.runtime.remember").unwrap();
        writeln!(out, "import androidx.compose.ui.input.pointer.PointerEventType").unwrap();
        writeln!(out, "import androidx.compose.ui.input.pointer.onPointerEvent").unwrap();
        writeln!(out, "import kotlin.math.abs").unwrap();
        writeln!(out, "import kotlin.math.sign").unwrap();
    }
    // #14810 — unconditional, like the layout imports around it. Emitting
    // `RoundedCornerShape`/`clip` without their imports is Kotlin that does
    // not compile, which is exactly how the XAML `Not()` helper went wrong in
    // #14793. An unused Kotlin import is a warning; a missing one is an error.
    // UI79 -- a dashed border is drawn, so it needs the draw-scope types.
    // `drawBehind` itself is imported by the per-edge block below; this
    // adds only what the dash stroke needs on top.
    if style.parts.iter().any(|part| {
        part.base.iter().any(|p| {
            p.name == "border-style"
                && matches!(p.value.trim().trim_matches('"'), "dashed" | "dotted")
        })
    }) {
        writeln!(out, "import androidx.compose.ui.draw.drawWithContent").unwrap();
        writeln!(out, "import androidx.compose.ui.geometry.CornerRadius").unwrap();
        writeln!(out, "import androidx.compose.ui.graphics.PathEffect").unwrap();
        writeln!(out, "import androidx.compose.ui.graphics.StrokeCap").unwrap();
        writeln!(out, "import androidx.compose.ui.graphics.drawscope.Stroke").unwrap();
    }
    // UI59 -- needed wherever a Row has children. An unused Kotlin import
    // is a warning and a missing one is an error, so over-approximating is
    // the safe direction; generating the modifier without its import is
    // exactly what `Unresolved reference 'wrapContentWidth'` looked like.
    if layout_contains_tag(&layout.root, "Row") {
        writeln!(out, "import androidx.compose.foundation.layout.wrapContentWidth").unwrap();
    }
    // UI79 -- only when a per-edge border is authored. `Offset` is already
    // imported by the drag-and-drop block above, so it is added here only
    // when that block did not run; a duplicate import is legal Kotlin but
    // reads like a mistake.
    if style_has_per_edge_border(style) {
        writeln!(out, "import androidx.compose.ui.draw.drawBehind").unwrap();
        writeln!(out, "import androidx.compose.ui.geometry.Size").unwrap();
        if !uses_drag {
            writeln!(out, "import androidx.compose.ui.geometry.Offset").unwrap();
        }
    }
    writeln!(out, "import androidx.compose.foundation.shape.RoundedCornerShape").unwrap();
    writeln!(out, "import androidx.compose.ui.draw.clip").unwrap();
    writeln!(out, "import androidx.compose.foundation.layout.Arrangement").unwrap();
    writeln!(out, "import androidx.compose.ui.text.font.FontWeight").unwrap();
    writeln!(out, "import androidx.compose.ui.draw.alpha").unwrap();
    writeln!(out, "import androidx.compose.foundation.layout.Column").unwrap();
    writeln!(out, "import androidx.compose.foundation.layout.Row").unwrap();
    writeln!(out, "import androidx.compose.foundation.layout.RowScope").unwrap();
    writeln!(out, "import androidx.compose.foundation.layout.Spacer").unwrap();
    // Unconditional, like every other layout import above: this block emits a
    // fixed preamble rather than deciding per-tree. `fillMaxSize` is used by
    // the HostScroll prefix (#14798); emitting the modifier without its import
    // would produce Kotlin that does not compile, which is exactly how the
    // XAML `Not()` helper went wrong in #14793.
    writeln!(out, "import androidx.compose.foundation.layout.fillMaxSize").unwrap();
    writeln!(
        out,
        "import androidx.compose.foundation.layout.fillMaxWidth"
    )
    .unwrap();
    writeln!(out, "import androidx.compose.foundation.layout.height").unwrap();
    // `min-height` (#14837) lowers to one of these two. Unconditional, like
    // every other layout import in this block -- emitting a modifier without
    // its import is Kotlin that does not compile, which is how the XAML
    // `Not()` helper went wrong in #14793 and why #14798 pins its import too.
    writeln!(out, "import androidx.compose.foundation.layout.fillMaxHeight").unwrap();
    writeln!(out, "import androidx.compose.foundation.layout.heightIn").unwrap();
    // #14833 -- same unconditional block, same reason: a modifier without
    // its import is Kotlin that does not compile.
    writeln!(out, "import androidx.compose.foundation.layout.widthIn").unwrap();
    writeln!(out, "import androidx.compose.foundation.layout.padding").unwrap();
    writeln!(out, "import androidx.compose.foundation.layout.width").unwrap();
    if uses_path {
        writeln!(out, "import androidx.compose.foundation.layout.offset").unwrap();
        writeln!(out, "import androidx.compose.foundation.layout.size").unwrap();
    }
    if uses_scroll {
        writeln!(out, "import androidx.compose.foundation.rememberScrollState").unwrap();
        writeln!(out, "import androidx.compose.foundation.verticalScroll").unwrap();
        // UI61 -- only when some `HostScroll` actually scrolls sideways.
        // A missing Kotlin import is an error and an unused one is a
        // warning, so the asymmetric-looking treatment here is
        // deliberate: `verticalScroll` stays unconditional under
        // `uses_scroll` (the same posture as #14810), while the
        // horizontal one is added only where it is used.
        if layout_scrolls_horizontally(&layout.root) {
            writeln!(out, "import androidx.compose.foundation.horizontalScroll").unwrap();
        }
    }
    writeln!(
        out,
        "import androidx.compose.foundation.text.BasicTextField"
    )
    .unwrap();
    writeln!(
        out,
        "import androidx.compose.foundation.text.KeyboardActions"
    )
    .unwrap();
    writeln!(
        out,
        "import androidx.compose.foundation.text.KeyboardOptions"
    )
    .unwrap();
    writeln!(out, "import androidx.compose.material.Button").unwrap();
    writeln!(out, "import androidx.compose.material.ButtonDefaults").unwrap();
    writeln!(out, "import androidx.compose.material.Checkbox").unwrap();
    if uses_icon || uses_progress_ring {
        writeln!(
            out,
            "import androidx.compose.material.CircularProgressIndicator"
        )
        .unwrap();
    }
    if uses_icon {
        writeln!(out, "import androidx.compose.material.LocalContentColor").unwrap();
    }
    writeln!(out, "import androidx.compose.material.RadioButton").unwrap();
    writeln!(out, "import androidx.compose.material.Slider").unwrap();
    writeln!(out, "import androidx.compose.material.Surface").unwrap();
    writeln!(out, "import androidx.compose.material.Text").unwrap();
    writeln!(out, "import androidx.compose.material.TextField").unwrap();
    if uses_navigation_split {
        writeln!(
            out,
            "import androidx.compose.material3.adaptive.navigationsuite.NavigationSuiteScaffoldLayout"
        )
        .unwrap();
        writeln!(
            out,
            "import androidx.compose.material3.adaptive.navigationsuite.NavigationSuiteType"
        )
        .unwrap();
    }
    if uses_checkbox_indeterminate {
        writeln!(out, "import androidx.compose.material.TriStateCheckbox").unwrap();
    }
    writeln!(out, "import androidx.compose.runtime.Composable").unwrap();
    // Only when the props object is emitted -- an unused import is a warning,
    // and Kotlin builds that treat warnings as errors would fail on it.
    if needs_props_object(&component.slots) && variant.is_none() {
        writeln!(out, "import androidx.compose.runtime.Immutable").unwrap();
    }
    if uses_drag {
        writeln!(
            out,
            "import androidx.compose.runtime.CompositionLocalProvider"
        )
        .unwrap();
        writeln!(out, "import androidx.compose.runtime.DisposableEffect").unwrap();
    }
    if uses_drag || uses_host_slider {
        writeln!(out, "import androidx.compose.runtime.getValue").unwrap();
        writeln!(out, "import androidx.compose.runtime.setValue").unwrap();
    }
    if uses_drag || uses_host_slider || uses_auto_focus {
        writeln!(out, "import androidx.compose.runtime.remember").unwrap();
    }
    if uses_drag {
        writeln!(out, "import androidx.compose.runtime.mutableStateOf").unwrap();
        writeln!(out, "import androidx.compose.runtime.rememberUpdatedState").unwrap();
        writeln!(
            out,
            "import androidx.compose.runtime.staticCompositionLocalOf"
        )
        .unwrap();
    }
    if uses_host_slider {
        writeln!(out, "import androidx.compose.runtime.mutableFloatStateOf").unwrap();
    }
    if uses_host_dialog || uses_auto_focus {
        writeln!(out, "import androidx.compose.runtime.LaunchedEffect").unwrap();
    }
    writeln!(out, "import androidx.compose.ui.Alignment").unwrap();
    writeln!(out, "import androidx.compose.ui.Modifier").unwrap();
    if uses_auto_focus {
        writeln!(out, "import androidx.compose.ui.focus.FocusRequester").unwrap();
        writeln!(out, "import androidx.compose.ui.focus.focusRequester").unwrap();
    }
    if uses_drag {
        writeln!(
            out,
            "import androidx.compose.ui.draganddrop.DragAndDropEvent"
        )
        .unwrap();
        writeln!(
            out,
            "import androidx.compose.ui.draganddrop.DragAndDropTarget"
        )
        .unwrap();
        // The outgoing transfer is built in MosaicPlatform.kt (UI89 §3.4):
        // `DragAndDropTransferAction` is desktop-only, and an Android build
        // refuses even an unused import of it.

        writeln!(out, "import androidx.compose.ui.geometry.Offset").unwrap();
        writeln!(out, "import androidx.compose.ui.geometry.Rect").unwrap();
    }
    // Key handling: the drag runtime's keyboard moves, and a text area's
    // Ctrl/Cmd+Enter commit. One gate per import, so a file using both still
    // imports each name once.
    if uses_drag || uses_multiline_commit {
        writeln!(out, "import androidx.compose.ui.input.key.Key").unwrap();
        writeln!(out, "import androidx.compose.ui.input.key.KeyEventType").unwrap();
    }
    if uses_multiline_commit {
        writeln!(out, "import androidx.compose.ui.input.key.isCtrlPressed").unwrap();
        writeln!(out, "import androidx.compose.ui.input.key.isMetaPressed").unwrap();
    }
    if uses_drag || uses_multiline_commit {
        writeln!(out, "import androidx.compose.ui.input.key.key").unwrap();
    }
    if uses_drag {
        writeln!(out, "import androidx.compose.ui.input.key.onKeyEvent").unwrap();
    }
    if uses_multiline_commit {
        writeln!(out, "import androidx.compose.ui.input.key.onPreviewKeyEvent").unwrap();
    }
    if uses_drag || uses_multiline_commit {
        writeln!(out, "import androidx.compose.ui.input.key.type").unwrap();
    }
    if uses_drag {
        writeln!(out, "import androidx.compose.ui.layout.boundsInRoot").unwrap();
        writeln!(
            out,
            "import androidx.compose.ui.layout.onGloballyPositioned"
        )
        .unwrap();
        writeln!(
            out,
            "import androidx.compose.ui.platform.LocalLayoutDirection"
        )
        .unwrap();
    }
    if uses_elevation {
        writeln!(out, "import androidx.compose.ui.draw.shadow").unwrap();
    }
    if uses_checkbox_indeterminate {
        writeln!(out, "import androidx.compose.ui.state.ToggleableState").unwrap();
    }
    writeln!(out, "import androidx.compose.ui.unit.IntOffset").unwrap();
    writeln!(out, "import androidx.compose.ui.unit.IntRect").unwrap();
    writeln!(out, "import androidx.compose.ui.unit.IntSize").unwrap();
    writeln!(out, "import androidx.compose.ui.unit.LayoutDirection").unwrap();
    writeln!(
        out,
        "import androidx.compose.ui.window.PopupPositionProvider"
    )
    .unwrap();
    writeln!(out, "import androidx.compose.ui.platform.testTag").unwrap();
    writeln!(out, "import androidx.compose.ui.graphics.Color").unwrap();
    if uses_path_canvas {
        writeln!(out, "import androidx.compose.ui.graphics.Path").unwrap();
        writeln!(out, "import androidx.compose.ui.graphics.drawscope.Stroke").unwrap();
    }
    writeln!(out, "import androidx.compose.ui.text.TextStyle").unwrap();
    if part_styles.uses_text_align() {
        writeln!(out, "import androidx.compose.ui.text.style.TextAlign").unwrap();
    }
    writeln!(out, "import androidx.compose.ui.text.font.FontFamily").unwrap();
    writeln!(out, "import androidx.compose.ui.text.input.ImeAction").unwrap();
    writeln!(out, "import androidx.compose.ui.text.input.KeyboardType").unwrap();
    if uses_host_slider {
        writeln!(out, "import kotlin.math.roundToInt").unwrap();
    }
    writeln!(
        out,
        "import androidx.compose.ui.semantics.contentDescription"
    )
    .unwrap();
    if uses_drag {
        writeln!(out, "import androidx.compose.ui.semantics.LiveRegionMode").unwrap();
        writeln!(out, "import androidx.compose.ui.semantics.liveRegion").unwrap();
        writeln!(out, "import androidx.compose.ui.semantics.onClick").unwrap();
        writeln!(out, "import androidx.compose.ui.semantics.stateDescription").unwrap();
    }
    if uses_host_dialog || uses_native_table_semantics || uses_text_heading {
        writeln!(out, "import androidx.compose.ui.semantics.heading").unwrap();
    }
    if uses_text_replacement_semantics {
        writeln!(
            out,
            "import androidx.compose.ui.semantics.clearAndSetSemantics"
        )
        .unwrap();
    }
    if uses_native_table_semantics {
        writeln!(out, "import androidx.compose.ui.semantics.CollectionInfo").unwrap();
        writeln!(
            out,
            "import androidx.compose.ui.semantics.CollectionItemInfo"
        )
        .unwrap();
        writeln!(out, "import androidx.compose.ui.semantics.collectionInfo").unwrap();
        writeln!(
            out,
            "import androidx.compose.ui.semantics.collectionItemInfo"
        )
        .unwrap();
    }
    if uses_button_selected {
        writeln!(out, "import androidx.compose.ui.semantics.selected").unwrap();
    }
    writeln!(out, "import androidx.compose.ui.semantics.semantics").unwrap();
    writeln!(out, "import androidx.compose.ui.unit.dp").unwrap();
    writeln!(out, "import androidx.compose.ui.unit.em").unwrap();
    writeln!(out, "import androidx.compose.ui.unit.sp").unwrap();
    writeln!(out, "import androidx.compose.ui.unit.TextUnit").unwrap();
    if uses_host_link || uses_host_dialog || uses_icon {
        writeln!(out, "import androidx.compose.material.MaterialTheme").unwrap();
    }
    if uses_host_link {
        writeln!(out, "import androidx.compose.ui.platform.LocalUriHandler").unwrap();
        writeln!(out, "import androidx.compose.ui.text.LinkAnnotation").unwrap();
        writeln!(out, "import androidx.compose.ui.text.SpanStyle").unwrap();
        writeln!(out, "import androidx.compose.ui.text.TextLinkStyles").unwrap();
        writeln!(out, "import androidx.compose.ui.text.buildAnnotatedString").unwrap();
        writeln!(out, "import androidx.compose.ui.text.withLink").unwrap();
        writeln!(out, "import androidx.compose.ui.text.style.TextDecoration").unwrap();
    }
    if uses_host_dialog {
        writeln!(out, "import androidx.compose.ui.window.Dialog").unwrap();
        writeln!(out, "import androidx.compose.ui.window.DialogProperties").unwrap();
        writeln!(out, "import androidx.compose.ui.window.Popup").unwrap();
        writeln!(out, "import androidx.compose.ui.window.PopupProperties").unwrap();
    }
    if uses_drag {
        writeln!(out, "import java.util.Base64").unwrap();
        writeln!(out, "import java.util.UUID").unwrap();
    }
    writeln!(out).unwrap();

    // Mosaic conditions use value truthiness, while Kotlin requires a
    // statically typed Boolean. Keep the helper file-private so separately
    // emitted component files can coexist in the same package without a
    // public declaration collision.
    writeln!(
        out,
        "private fun _mosaicTruthy(value: Any?): Boolean = when (value) {{"
    )
    .unwrap();
    writeln!(out, "    null -> false").unwrap();
    writeln!(out, "    is Boolean -> value").unwrap();
    writeln!(out, "    is Number -> value.toDouble() != 0.0").unwrap();
    writeln!(out, "    is String -> value.isNotEmpty()").unwrap();
    writeln!(out, "    is Collection<*> -> value.isNotEmpty()").unwrap();
    writeln!(out, "    is Map<*, *> -> value.isNotEmpty()").unwrap();
    writeln!(out, "    else -> true").unwrap();
    writeln!(out, "}}").unwrap();
    writeln!(out).unwrap();
    // Every `If` branch runs inside this non-inline composable, so its body
    // compiles to its own JVM method (see `emit_if_compose`). File-private
    // like `_mosaicTruthy`, for the same reason.
    writeln!(out, "@Composable").unwrap();
    writeln!(
        out,
        "private fun _MosaicBranch(content: @Composable () -> Unit) {{"
    )
    .unwrap();
    writeln!(out, "    content()").unwrap();
    writeln!(out, "}}").unwrap();
    writeln!(out).unwrap();

    if uses_host_link {
        out.push_str(&emit_host_link_helper());
        writeln!(out).unwrap();
    }
    if uses_icon {
        out.push_str(&emit_icon_helper());
        writeln!(out).unwrap();
    }
    if uses_host_slider {
        out.push_str(&emit_host_slider_helper());
        writeln!(out).unwrap();
    }
    if uses_auto_focus {
        out.push_str(&emit_auto_focus_helper());
        writeln!(out).unwrap();
    }
    if uses_fill_fraction {
        out.push_str(&emit_fill_fraction_helper());
        writeln!(out).unwrap();
    }
    if !part_styles.wrap_rows.is_empty() {
        out.push_str(&emit_wrap_row_helper());
        writeln!(out).unwrap();
    }
    if uses_drag {
        out.push_str(&emit_drag_helpers());
        writeln!(out).unwrap();
    }

    // The interface -- event type and props classes -- only in the default
    // layout's file; a variant reuses it (see `from_pipeline_variant`).
    let declares_interface = variant.is_none();
    if declares_interface {
        out.push_str(&emit_event_sealed_class(&name, &component.emits)?);
        writeln!(out).unwrap();
    }
    let composable = emit_composable_function(
        &name,
        &component.slots,
        &layout.root,
        &component.emits,
        &part_styles,
        declares_interface,
    )?;
    match variant {
        None => out.push_str(&composable),
        Some(variant) => {
            let root = variant_composable_name(&name, variant).ok_or_else(|| {
                PipelineEmitError::UnsafeSlotName(format!(
                    "layout variant `{variant}` cannot name a Kotlin composable"
                ))
            })?;
            // The root is the one public `fun`, written at a line start as
            // `fun <C>(`; sections are `private fun <C>Section<n>(`, and so
            // file-scoped already. Exactly one must be renamed.
            let default_root = format!("\nfun {name}(\n");
            if composable.matches(&default_root).count() != 1 {
                return Err(PipelineEmitError::UnsafeSlotName(format!(
                    "layout variant `{variant}`: expected one `fun {name}(` to rename"
                )));
            }
            out.push_str(&composable.replacen(&default_root, &format!("\nfun {root}(\n"), 1));
        }
    }

    Ok(PipelineEmitResult {
        output: out,
        component_name: name,
    })
}

fn layout_contains_tag(node: &LayoutNode, tag: &str) -> bool {
    node.tag == tag
        || node
            .children
            .iter()
            .any(|child| layout_contains_tag(child, tag))
}

/// Does any text field commit from a text area (UI25 §4's Ctrl/Cmd+Enter)?
/// Gates the key-event imports that commit handler needs.
fn layout_has_multiline_commit(node: &LayoutNode) -> bool {
    (matches!(node.tag.as_str(), "HostInput" | "Input")
        && matches!(find_prop_value(node, "multiline"), Some(LayoutPropValue::Keyword(v)) if v == "true")
        && find_emit_ref_prop(node, "onCommit").is_some())
        || node.children.iter().any(layout_has_multiline_commit)
}

fn layout_contains_keyword_prop(node: &LayoutNode, name: &str, value: &str) -> bool {
    matches!(find_prop_value(node, name), Some(LayoutPropValue::Keyword(v)) if v == value)
        || node
            .children
            .iter()
            .any(|child| layout_contains_keyword_prop(child, name, value))
}

fn emit_auto_focus_helper() -> String {
    r#"@Composable
private fun _MosaicAutoFocus(content: @Composable (Modifier) -> Unit) {
    val requester = remember { FocusRequester() }
    LaunchedEffect(requester) { requester.requestFocus() }
    content(Modifier.focusRequester(requester))
}
"#
    .to_string()
}

/// Emit the shared slider wrapper used by generated components.
///
/// Compose's `onValueChangeFinished` callback carries no value. Keeping the
/// live drag value inside this composable ensures a release-time Mosaic event
/// receives the exact final thumb position even when the Rust-engine state
/// update has not recomposed the controlled parent yet.
fn emit_host_slider_helper() -> String {
    r#"@Composable
private fun _mosaicHostSlider(
    value: Double,
    valueRange: ClosedFloatingPointRange<Float>,
    steps: Int,
    enabled: Boolean,
    modifier: Modifier = Modifier,
    onValueChange: ((Double) -> Unit)? = null,
    onValueChangeFinished: ((Double) -> Unit)? = null,
) {
    var liveValue by remember(value) { mutableFloatStateOf(value.toFloat()) }
    Slider(
        value = liveValue.coerceIn(valueRange.start, valueRange.endInclusive),
        onValueChange = { nextValue ->
            liveValue = nextValue
            onValueChange?.invoke(nextValue.toDouble())
        },
        modifier = modifier,
        enabled = enabled,
        valueRange = valueRange,
        steps = steps,
        onValueChangeFinished = {
            onValueChangeFinished?.invoke(liveValue.toDouble())
        },
    )
}
"#
    .to_string()
}

/// Emit the shared Compose link primitive used by every generated component.
///
/// `LinkAnnotation.Url` delegates external navigation to Compose's platform
/// `UriHandler`. `LinkAnnotation.Clickable` keeps internal navigation inside
/// Mosaic dispatch while retaining text-link semantics for focus, keyboard
/// activation, and assistive technology. Keeping the URI handler inside this
/// composable also avoids application-owned glue and duplicate local names when
/// several links share one generated layout scope.
///
/// #13052: a *slot-bound* `href` is unknown at compile time (unlike a
/// literal, rejected up front in `host_link_href_expr`), so it's
/// validated here at runtime, once, for every call site regardless of
/// whether `href` came from a literal or a slot. When the scheme is
/// disallowed, the link degrades to the same inert `Clickable` shape
/// the `external == false` branch already uses -- neither
/// `onActivate` nor `uriHandler.openUri` fires, matching the "no
/// navigation target" outcome the XAML backend's `SafeNavigateUri`
/// fix (#12038) settled on for a null Uri.
fn emit_host_link_helper() -> String {
    r#"@Composable
private fun _mosaicHostLink(
    href: String,
    label: String,
    external: Boolean,
    modifier: Modifier = Modifier,
    textStyle: TextStyle = TextStyle.Default,
    onActivate: (() -> Unit)? = null,
) {
    val uriHandler = LocalUriHandler.current
    val linkColor = if (textStyle.color == Color.Unspecified) {
        MaterialTheme.colors.primary
    } else {
        textStyle.color
    }
    val linkStyles = TextLinkStyles(
        style = SpanStyle(color = linkColor, textDecoration = TextDecoration.Underline),
    )
    val link = if (!external) {
        LinkAnnotation.Clickable(tag = href, styles = linkStyles) {
            onActivate?.invoke()
        }
    } else if (!_mosaicIsSafeUri(href)) {
        LinkAnnotation.Clickable(tag = href, styles = linkStyles) {
            // Disallowed URI scheme -- no navigation, no dispatch.
        }
    } else if (onActivate == null) {
        LinkAnnotation.Url(url = href, styles = linkStyles)
    } else {
        LinkAnnotation.Url(url = href, styles = linkStyles) { annotation ->
            onActivate()
            uriHandler.openUri((annotation as LinkAnnotation.Url).url)
        }
    }
    Text(
        text = buildAnnotatedString {
            withLink(link) { append(label) }
        },
        modifier = modifier,
        style = textStyle,
    )
}

private fun _mosaicIsSafeUri(raw: String): Boolean {
    // #13052 hardening: normalize like the WHATWG URL parser does
    // before scheme detection -- trim leading/trailing C0-control-or-
    // space (code <= 0x20, not just Kotlin's narrower `isWhitespace`
    // class -- a round-2 review caught that gap), strip every
    // embedded tab/CR/LF. Without this, a scheme hidden behind a
    // control byte (e.g. "javascript:...") reads as "no scheme,
    // therefore safe," but a real consumer strips that byte and
    // navigates it as javascript:.
    val normalized = raw.trim { it.code <= 0x20 }.replace(Regex("[\t\r\n]"), "")
    val schemeMatch = Regex("^([a-zA-Z][a-zA-Z0-9+.-]*):").find(normalized) ?: return true
    val scheme = schemeMatch.groupValues[1].lowercase()
    return scheme == "http" || scheme == "https" || scheme == "mailto"
}
"#
    .to_string()
}

/// Emit the shared native icon vocabulary used by generated Compose layouts.
///
/// The dependency-free glyph table follows the kernel contract's native-font
/// model and works in every generated Compose project without an external icon
/// artifact. Semantic `spinner` content becomes a real indeterminate progress
/// control instead of a static character. Unknown names retain a visible
/// diamond fallback while preserving the authored accessibility description.
fn emit_icon_helper() -> String {
    r#"private fun _mosaicIconGlyph(name: String): String = when (
    name.trim().lowercase().replace("_", "-")
) {
    "add", "plus" -> "+"
    "close", "dismiss", "x" -> "×"
    "home" -> "⌂"
    "refresh", "reload" -> "↻"
    "settings", "gear" -> "⚙"
    "star", "favorite" -> "★"
    else -> "◇"
}

@Composable
private fun _mosaicIcon(
    glyph: String,
    description: String,
    modifier: Modifier = Modifier,
    tint: Color? = null,
    fontSize: TextUnit = 24.sp,
) {
    if (glyph.trim().equals("spinner", ignoreCase = true)) {
        CircularProgressIndicator(
            modifier = modifier.semantics { contentDescription = description },
            color = tint ?: MaterialTheme.colors.primary,
        )
    } else {
        Text(
            text = _mosaicIconGlyph(glyph),
            modifier = modifier.semantics { contentDescription = description },
            color = tint ?: LocalContentColor.current,
            fontSize = fontSize,
        )
    }
}
"#
    .to_string()
}

/// Emit the package-independent Compose Desktop drag/drop runtime.
///
/// Native pointer/touch drags use Compose's `dragAndDropSource` and
/// `dragAndDropTarget` modifiers. The same target object handles keyboard
/// drops, so payload construction and acceptance cannot drift. A private
/// CompositionLocal gives every mounted Mosaic component its own target
/// registry and stamps pointer payloads with that instance id.
/// `MosaicPlatform.kt` for Compose Desktop (UI89 §3.4): the AWT half of
/// drag and drop that generated components call. The Android project supplies
/// its own file with the same four functions ([`ANDROID_PLATFORM_KT`]).
pub const DESKTOP_PLATFORM_KT: &str = r#"// AUTO-GENERATED by mosaic-compile. The desktop half of Mosaic's platform seams (UI89 §3.4).
@file:OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class)
import androidx.compose.ui.draganddrop.DragAndDropEvent
import androidx.compose.ui.draganddrop.DragAndDropTransferAction
import androidx.compose.ui.draganddrop.DragAndDropTransferData
import androidx.compose.ui.draganddrop.DragAndDropTransferable
import androidx.compose.ui.draganddrop.awtTransferable
import androidx.compose.ui.geometry.Offset
import java.awt.datatransfer.DataFlavor
import java.awt.datatransfer.StringSelection
import java.awt.dnd.DropTargetDragEvent
import java.awt.dnd.DropTargetDropEvent

/** The text a drag carries, or null for a drag that is not Mosaic's. */
internal fun mosaicDragText(event: DragAndDropEvent): String? = runCatching {
    event.awtTransferable.getTransferData(DataFlavor.stringFlavor) as? String
}.getOrNull()

// Compose Desktop keeps `positionInRoot` internal even though its native
// AWT event is public at the bytecode boundary. Read that public getter once
// here so UI35 can still produce before/into/after without duplicating hit
// testing in each emitted target.
internal fun mosaicDragPosition(event: DragAndDropEvent): Offset? = runCatching {
    val nativeEvent = event.javaClass.getMethod("getNativeEvent").invoke(event)
    val point = when (nativeEvent) {
        is DropTargetDragEvent -> nativeEvent.location
        is DropTargetDropEvent -> nativeEvent.location
        else -> return@runCatching null
    }
    Offset(point.x.toFloat(), point.y.toFloat())
}.getOrNull()

/** The outgoing transfer for a drag carrying `text`; `onCompleted` runs when it ends. */
internal fun mosaicDragTransfer(text: String, onCompleted: () -> Unit): DragAndDropTransferData =
    DragAndDropTransferData(
        transferable = DragAndDropTransferable(StringSelection(text)),
        supportedActions = listOf(DragAndDropTransferAction.Move),
        onTransferCompleted = { onCompleted() },
    )

/**
 * A drop target saw its drag end. Nothing to do here: AWT reports the end to
 * the source itself, through `onTransferCompleted` above.
 */
@Suppress("UNUSED_PARAMETER")
internal fun mosaicDragEnded(event: DragAndDropEvent) {}
"#;

/// `MosaicPlatform.kt` for Android (UI89 §3.4): the same four functions over
/// Android's `DragEvent`.
///
/// Two things differ from AWT, and both are handled here so the components
/// stay shared:
///
/// | AWT | Android | so |
/// |---|---|---|
/// | the transferable is readable on every event | `clipData` arrives only with the drop | the text also rides in `localState`, which every event of an in-app drag carries, so a target can accept, enter and hover before the drop |
/// | the source is told when its drag ends | nothing tells the source | every interested target's `onEnded` calls `mosaicDragEnded`, which runs the source's `onCompleted` once |
///
/// A drag no component's target was interested in reaches its source through
/// `MosaicDragEndWatcher`, the window-wide target `MosaicActivity` wraps the
/// app in: interested in every Mosaic drag, accepting none, ending each.
pub const ANDROID_PLATFORM_KT: &str = r#"// AUTO-GENERATED by mosaic-compile. The Android half of Mosaic's platform seams (UI89 §3.4).
@file:OptIn(
    androidx.compose.ui.ExperimentalComposeUiApi::class,
    androidx.compose.foundation.ExperimentalFoundationApi::class,
)
import android.content.ClipData
import androidx.compose.foundation.draganddrop.dragAndDropTarget
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draganddrop.DragAndDropEvent
import androidx.compose.ui.draganddrop.DragAndDropTarget
import androidx.compose.ui.draganddrop.DragAndDropTransferData
import androidx.compose.ui.draganddrop.toAndroidDragEvent
import androidx.compose.ui.geometry.Offset
import java.util.concurrent.atomic.AtomicBoolean

/** What an in-app drag carries beside its clip: the text, and who to tell when it ends. */
private class MosaicDrag(val text: String, private val onCompleted: () -> Unit) {
    private val completed = AtomicBoolean(false)

    fun complete() {
        if (completed.compareAndSet(false, true)) onCompleted()
    }
}

/** The text a drag carries, or null for a drag that is not Mosaic's. */
internal fun mosaicDragText(event: DragAndDropEvent): String? = runCatching {
    val dragEvent = event.toAndroidDragEvent()
    (dragEvent.localState as? MosaicDrag)?.text
        ?: dragEvent.clipData?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text?.toString()
}.getOrNull()

/** Where the pointer is, in the coordinates of the view that hosts the composition. */
internal fun mosaicDragPosition(event: DragAndDropEvent): Offset? = runCatching {
    val dragEvent = event.toAndroidDragEvent()
    Offset(dragEvent.x, dragEvent.y)
}.getOrNull()

/** The outgoing transfer for a drag carrying `text`; `onCompleted` runs when it ends. */
internal fun mosaicDragTransfer(text: String, onCompleted: () -> Unit): DragAndDropTransferData =
    DragAndDropTransferData(
        clipData = ClipData.newPlainText("mosaic", text),
        localState = MosaicDrag(text, onCompleted),
    )

/** A drop target saw its drag end: tell the source, once. */
internal fun mosaicDragEnded(event: DragAndDropEvent) {
    runCatching { (event.toAndroidDragEvent().localState as? MosaicDrag)?.complete() }
}

/**
 * The app's content inside one drop target over the whole window, interested
 * in every Mosaic drag and accepting none (UI89 §3.5). Android tells a drag's
 * end only to the targets that were interested in it, and never the source,
 * so a drag no component wanted -- let go over empty space, or over targets of
 * another kind -- would never reach its source, which would stay mid-drag.
 * This target's `onEnded` runs for every one of them. The components' own
 * targets still decide every drop, and the completion runs once however many
 * targets report the end. Constraints pass through unchanged, so the content
 * lays out as it would without the wrapper.
 */
@Composable
internal fun MosaicDragEndWatcher(content: @Composable () -> Unit) {
    val watcher = remember {
        object : DragAndDropTarget {
            override fun onDrop(event: DragAndDropEvent): Boolean = false

            override fun onEnded(event: DragAndDropEvent) = mosaicDragEnded(event)
        }
    }
    Box(
        modifier = Modifier
            .fillMaxSize()
            .dragAndDropTarget(
                shouldStartDragAndDrop = { event -> mosaicIsMosaicDrag(event) },
                target = watcher,
            ),
        propagateMinConstraints = true,
    ) {
        content()
    }
}

/** Whether a drag is one of Mosaic's own, started by `mosaicDragTransfer`. */
private fun mosaicIsMosaicDrag(event: DragAndDropEvent): Boolean =
    runCatching { event.toAndroidDragEvent().localState is MosaicDrag }.getOrDefault(false)
"#;

fn emit_drag_helpers() -> String {
    r#"private data class _MosaicDragData(
    val scopeId: String,
    val key: String,
    val kind: String,
    val label: String,
) {
    fun encode(): String = listOf(scopeId, key, kind, label).joinToString(".") {
        Base64.getUrlEncoder().withoutPadding().encodeToString(it.toByteArray(Charsets.UTF_8))
    }.let { "mosaic-drag-v1.$it" }

    companion object {
        fun decode(value: String): _MosaicDragData? {
            val parts = value.split('.')
            if (parts.size != 5 || parts[0] != "mosaic-drag-v1") return null
            return runCatching {
                val decoder = Base64.getUrlDecoder()
                val decoded = parts.drop(1).map {
                    decoder.decode(it).toString(Charsets.UTF_8)
                }
                _MosaicDragData(decoded[0], decoded[1], decoded[2], decoded[3])
            }.getOrNull()
        }
    }
}

// The platform half of drag and drop lives in MosaicPlatform.kt, one per
// platform (UI89 §3.4): reading the dragged text, the drop position, and
// building the outgoing transfer.
private fun _mosaicDragData(event: DragAndDropEvent): _MosaicDragData? =
    mosaicDragText(event)?.let(_MosaicDragData::decode)

private fun _mosaicDragPosition(event: DragAndDropEvent): Offset? = mosaicDragPosition(event)

private class _MosaicDropTargetState(
    private val scope: _MosaicDragScope,
) {
    var targetKey: String = ""
    var disabled: Boolean = false
    var acceptsKinds: List<String>? = null
    var bounds: Rect = Rect.Zero
    var onDragEnter: ((_MosaicDragData) -> Unit)? = null
    var onDragLeave: ((_MosaicDragData) -> Unit)? = null
    var onDropHover: ((_MosaicDragData, String) -> Unit)? = null
    var onDrop: ((_MosaicDragData, String) -> Unit)? = null
    private var position: String = "into"

    fun accepts(data: _MosaicDragData): Boolean =
        data.scopeId == scope.id && !disabled && (acceptsKinds?.contains(data.kind) ?: true)

    fun enter(data: _MosaicDragData) {
        if (accepts(data)) onDragEnter?.invoke(data)
    }

    fun leave(data: _MosaicDragData) {
        if (data.scopeId == scope.id) onDragLeave?.invoke(data)
    }

    fun hover(data: _MosaicDragData, nextPosition: String) {
        if (!accepts(data)) return
        position = nextPosition
        onDropHover?.invoke(data, nextPosition)
    }

    fun positionFor(pointer: Offset?): String {
        if (bounds.height <= 0f) return "into"
        val ratio = ((pointer?.y ?: bounds.center.y) - bounds.top) / bounds.height
        return when {
            ratio < 1f / 3f -> "before"
            ratio > 2f / 3f -> "after"
            else -> "into"
        }
    }

    fun accept(data: _MosaicDragData, keyboardPosition: String? = null): Boolean {
        if (!accepts(data)) return false
        val acceptedPosition = keyboardPosition ?: position
        scope.markAccepted(data)
        onDrop?.invoke(data, acceptedPosition)
        scope.announce("Dropped ${data.label} on $targetKey.")
        return true
    }
}

private class _MosaicDragScope {
    val id: String = UUID.randomUUID().toString()
    var announcement by mutableStateOf("Drag and drop ready.")
        private set
    private val targets = mutableListOf<_MosaicDropTargetState>()
    private var active: _MosaicDragData? = null
    private var activeTarget: _MosaicDropTargetState? = null
    private var onDragEnd: ((Boolean) -> Unit)? = null
    private var acceptedPointer: _MosaicDragData? = null

    fun register(target: _MosaicDropTargetState) {
        if (target !in targets) targets += target
    }

    fun unregister(target: _MosaicDropTargetState) {
        targets -= target
        if (activeTarget === target) activeTarget = null
    }

    fun announce(message: String) {
        announcement = message
    }

    fun grab(
        data: _MosaicDragData,
        onDragStart: (() -> Unit)?,
        onEnd: ((Boolean) -> Unit)?,
    ) {
        if (active != null) return
        active = data
        activeTarget = null
        onDragEnd = onEnd
        onDragStart?.invoke()
        announce("Grabbed ${data.label}. Use arrow keys to choose a target, then press Space or Enter to drop.")
    }

    fun step(delta: Int): Boolean {
        val data = active ?: return false
        val eligible = targets.filter { it.accepts(data) }
        if (eligible.isEmpty()) {
            announce("No available drop targets.")
            return true
        }
        val previous = activeTarget
        var index = if (previous == null) -1 else eligible.indexOf(previous)
        index = (index + delta).mod(eligible.size)
        val next = eligible[index]
        if (previous !== next) {
            previous?.leave(data)
            next.enter(data)
        }
        next.hover(data, "into")
        activeTarget = next
        announce("Move to ${next.targetKey}, position ${index + 1} of ${eligible.size}.")
        return true
    }

    fun drop(): Boolean {
        val data = active ?: return false
        val target = activeTarget ?: return false
        if (!target.accept(data, "into")) return false
        finishKeyboard(true)
        return true
    }

    fun toggle(
        data: _MosaicDragData,
        onDragStart: (() -> Unit)?,
        onEnd: ((Boolean) -> Unit)?,
    ) {
        if (active == null) {
            grab(data, onDragStart, onEnd)
        } else if (!drop()) {
            cancel()
        }
    }

    fun cancel(): Boolean {
        val data = active ?: return false
        activeTarget?.leave(data)
        announce("Cancelled drag.")
        finishKeyboard(false)
        return true
    }

    private fun finishKeyboard(dropped: Boolean) {
        val callback = onDragEnd
        active = null
        activeTarget = null
        onDragEnd = null
        acceptedPointer = null
        callback?.invoke(dropped)
    }

    fun markAccepted(data: _MosaicDragData) {
        acceptedPointer = data
    }

    fun finishPointer(data: _MosaicDragData): Boolean {
        val dropped = acceptedPointer == data
        acceptedPointer = null
        if (!dropped) announce("Cancelled drag.")
        return dropped
    }
}

private val _mosaicDragScopeLocal = staticCompositionLocalOf<_MosaicDragScope> {
    error("Mosaic drag primitives require a component drag scope")
}

@Composable
private fun _mosaicDraggable(
    key: String,
    kind: String,
    label: String,
    disabled: Boolean,
    onDragStart: (() -> Unit)? = null,
    onDragEnd: ((Boolean) -> Unit)? = null,
    content: @Composable () -> Unit,
) {
    val scope = _mosaicDragScopeLocal.current
    val layoutDirection = LocalLayoutDirection.current
    val data = remember(scope.id, key, kind, label) {
        _MosaicDragData(scope.id, key, kind, label)
    }
    val currentStart by rememberUpdatedState(onDragStart)
    val currentEnd by rememberUpdatedState(onDragEnd)
    val sourceModifier = if (disabled) {
        Modifier
    } else {
        Modifier.dragAndDropSource { _ ->
            currentStart?.invoke()
            scope.announce("Grabbed ${data.label}.")
            mosaicDragTransfer(data.encode()) {
                currentEnd?.invoke(scope.finishPointer(data))
            }
        }
    }
    val keyboardModifier = Modifier
        .semantics {
            contentDescription = "Draggable ${data.label}. Press Space or Enter to grab."
            stateDescription = scope.announcement
            liveRegion = LiveRegionMode.Polite
            onClick(label = "Grab or drop ${data.label}") {
                if (disabled) {
                    false
                } else {
                    scope.toggle(data, currentStart, currentEnd)
                    true
                }
            }
        }
        .onKeyEvent { event ->
            if (event.type != KeyEventType.KeyDown) {
                false
            } else when (event.key) {
                Key.Escape -> {
                    scope.cancel()
                }
                Key.Spacebar, Key.Enter -> {
                    if (disabled) false else {
                        scope.toggle(data, currentStart, currentEnd)
                        true
                    }
                }
                Key.DirectionDown -> scope.step(1)
                Key.DirectionUp -> scope.step(-1)
                Key.DirectionRight -> {
                    scope.step(if (layoutDirection == LayoutDirection.Ltr) 1 else -1)
                }
                Key.DirectionLeft -> {
                    scope.step(if (layoutDirection == LayoutDirection.Ltr) -1 else 1)
                }
                else -> false
            }
        }
        .focusable(enabled = !disabled)
    Box(modifier = sourceModifier.then(keyboardModifier), propagateMinConstraints = true) {
        content()
    }
}

@Composable
private fun _mosaicDropTarget(
    targetKey: String,
    acceptsKinds: List<String>?,
    disabled: Boolean,
    onDragEnter: ((_MosaicDragData) -> Unit)? = null,
    onDragLeave: ((_MosaicDragData) -> Unit)? = null,
    onDropHover: ((_MosaicDragData, String) -> Unit)? = null,
    onDrop: ((_MosaicDragData, String) -> Unit)? = null,
    content: @Composable () -> Unit,
) {
    val scope = _mosaicDragScopeLocal.current
    val state = remember(scope) { _MosaicDropTargetState(scope) }
    state.targetKey = targetKey
    state.acceptsKinds = acceptsKinds
    state.disabled = disabled
    state.onDragEnter = onDragEnter
    state.onDragLeave = onDragLeave
    state.onDropHover = onDropHover
    state.onDrop = onDrop
    DisposableEffect(scope, state) {
        scope.register(state)
        onDispose { scope.unregister(state) }
    }
    val nativeTarget = remember(state) {
        object : DragAndDropTarget {
            private var data: _MosaicDragData? = null

            override fun onEntered(event: DragAndDropEvent) {
                _mosaicDragData(event)?.takeIf(state::accepts)?.also {
                    data = it
                    state.enter(it)
                }
            }

            override fun onMoved(event: DragAndDropEvent) {
                val current = data ?: _mosaicDragData(event)?.takeIf(state::accepts) ?: return
                state.hover(current, state.positionFor(_mosaicDragPosition(event)))
            }

            override fun onExited(event: DragAndDropEvent) {
                data?.let(state::leave)
                data = null
            }

            override fun onDrop(event: DragAndDropEvent): Boolean {
                val current = data ?: _mosaicDragData(event) ?: return false
                val accepted = state.accept(current)
                data = null
                return accepted
            }

            override fun onEnded(event: DragAndDropEvent) {
                data = null
                mosaicDragEnded(event)
            }
        }
    }
    Box(
        modifier = Modifier
            .onGloballyPositioned { state.bounds = it.boundsInRoot() }
            .dragAndDropTarget(
                shouldStartDragAndDrop = { event ->
                    _mosaicDragData(event)?.let(state::accepts) == true
                },
                target = nativeTarget,
            )
            .semantics {
                contentDescription = "Drop target $targetKey"
                stateDescription = scope.announcement
                liveRegion = LiveRegionMode.Polite
            },
        propagateMinConstraints = true,
    ) {
        content()
    }
}
"#
    .to_string()
}

// =====================================================================
// Event sealed class
// =====================================================================

fn emit_event_sealed_class(
    component_name: &str,
    emits: &[EmitDecl],
) -> Result<String, PipelineEmitError> {
    let mut out = String::new();
    writeln!(out, "sealed class {component_name}Event {{").unwrap();
    writeln!(out, "    abstract val mosaicName: String").unwrap();
    writeln!(
        out,
        "    open val mosaicPayload: Map<String, Any?> = emptyMap()"
    )
    .unwrap();
    writeln!(
        out,
        "    val mosaicEnvelope: Map<String, Any?> get() = mapOf(\"event\" to mosaicName) + mosaicPayload"
    )
    .unwrap();
    for e in emits {
        let case = pascalize(&strip_on_prefix(&e.name));
        validate_safe_identifier(&case).map_err(PipelineEmitError::UnsafeEmitName)?;
        if e.params.is_empty() {
            // Parameterless events are singletons in Kotlin — `data object`
            // is the idiomatic shape and exposes `equals` / `hashCode`
            // automatically.
            writeln!(out, "    data object {case} : {component_name}Event() {{").unwrap();
            writeln!(
                out,
                "        override val mosaicName: String = \"{}\"",
                escape_kotlin_string(&e.name)
            )
            .unwrap();
            writeln!(out, "    }}").unwrap();
        } else {
            let params: Vec<String> = e
                .params
                .iter()
                .map(|p| {
                    let field = to_camel_case_first_lower(&p.name);
                    let ty = emit_payload_type_to_kotlin(&p.r#type);
                    format!("val {field}: {ty}")
                })
                .collect();
            writeln!(
                out,
                "    data class {case}({params}) : {component_name}Event() {{",
                params = params.join(", ")
            )
            .unwrap();
            writeln!(
                out,
                "        override val mosaicName: String = \"{}\"",
                escape_kotlin_string(&e.name)
            )
            .unwrap();
            let payload_entries = e
                .params
                .iter()
                .map(|p| {
                    let field = to_camel_case_first_lower(&p.name);
                    format!("\"{}\" to {field}", escape_kotlin_string(&field))
                })
                .collect::<Vec<_>>()
                .join(", ");
            writeln!(
                out,
                "        override val mosaicPayload: Map<String, Any?> get() = mapOf({payload_entries})"
            )
            .unwrap();
            writeln!(out, "    }}").unwrap();
        }
    }
    writeln!(out, "}}").unwrap();
    Ok(out)
}

// =====================================================================
// Composable function
// =====================================================================

fn emit_composable_function(
    component_name: &str,
    slots: &[SlotDecl],
    layout_root: &LayoutNode,
    emits: &[EmitDecl],
    part_styles: &PartStyleMap,
    declares_interface: bool,
) -> Result<String, PipelineEmitError> {
    if should_split_root_sections(layout_root) {
        return emit_split_composable_function(
            component_name,
            slots,
            layout_root,
            emits,
            part_styles,
            declares_interface,
        );
    }

    let mut out = String::new();
    let grouped = needs_props_object(slots);
    if grouped && declares_interface {
        emit_props_data_class(&mut out, component_name, slots)?;
    }
    writeln!(out, "@OptIn(ExperimentalFoundationApi::class)").unwrap();
    writeln!(out, "@Composable").unwrap();
    writeln!(out, "fun {component_name}(").unwrap();
    if grouped {
        writeln!(out, "    props: {component_name}Props,").unwrap();
    } else {
        emit_composable_parameters_only(&mut out, slots)?;
    }
    writeln!(out, "    dispatch: ({component_name}Event) -> Unit,").unwrap();
    writeln!(out, ") {{").unwrap();
    if grouped {
        emit_props_destructuring(&mut out, slots)?;
    }
    if layout_contains_tag(layout_root, "HostDraggable")
        || layout_contains_tag(layout_root, "HostDropTarget")
    {
        writeln!(
            out,
            "    val `mosaic$dragScope` = remember {{ _MosaicDragScope() }}"
        )
        .unwrap();
        writeln!(
            out,
            "    CompositionLocalProvider(_mosaicDragScopeLocal provides `mosaic$dragScope`) {{"
        )
        .unwrap();
        out.push_str(&emit_compose_tree(
            layout_root,
            2,
            component_name,
            emits,
            part_styles,
            None,
            None,
            None,
            None,
            false,
        )?);
        writeln!(out, "    }}").unwrap();
    } else {
        out.push_str(&emit_compose_tree(
            layout_root,
            1,
            component_name,
            emits,
            part_styles,
            None,
            None,
            None,
            None,
            false,
        )?);
    }
    writeln!(out, "}}").unwrap();
    Ok(out)
}

fn should_split_root_sections(layout_root: &LayoutNode) -> bool {
    is_splittable_container(layout_root) && layout_root.children.len() > 1
}

/// Whether a node is a container whose children can become their own section
/// functions -- it keeps its frame and styles, and its children move out.
///
/// `HostScroll` belongs here because it lowers to a `Column` with a scroll
/// modifier, so it splits exactly like one. Leaving it out made a single
/// scroll wrapper a hard stop for the recursion below: TaskApp's oversized
/// section sat directly under one, and splitting halted at the wrapper with
/// 80,000 characters still inside it (#14736).
/// Whether a style chain already decides the container's width, in which case
/// the emitter's default `fillMaxWidth()` must not be prepended.
///
/// `width` is an explicit size; `fillMaxWidth`/`fillMaxSize` already say it;
/// `weight` makes the parent distribute the space instead (#14795).
fn chain_sets_own_width(chain: &str) -> bool {
    chain.contains(".width(")
        || chain.contains(".fillMaxWidth(")
        || chain.contains(".fillMaxSize(")
        || chain.contains(".weight(")
        || chain.contains(".requiredWidth(")
        // `.widthIn(` counts, but it emits its OWN `.fillMaxWidth()` right
        // after itself -- see the `max-width` arm. The prepended default
        // cannot be used here because it would land in the wrong ORDER, and
        // the order is not symmetric (#14833).
        || chain.contains(".widthIn(")
}


/// Map a CSS `font-weight` to a Compose `FontWeight`.
///
/// CSS spells weight as a number or one of a few keywords; Compose has named
/// constants for the nine hundreds and a `FontWeight(Int)` constructor for
/// anything else. The named constants are used where they exist because the
/// generated Kotlin is meant to be readable.
///
/// `lighter`/`bolder` are deliberately unmapped: both are RELATIVE to the
/// inherited weight, and this lowering has no inherited value to resolve them
/// against. Guessing `Light`/`Bold` would be wrong for any parent that is not
/// already normal, so they fall through to the drop report (#14810) and say so
/// instead.
fn compose_font_weight(value: &str) -> Option<String> {
    let v = value.trim();
    let numeric = match v {
        "normal" => Some(400),
        "bold" => Some(700),
        other => other.parse::<u16>().ok(),
    }?;
    let named = match numeric {
        100 => "Thin",
        200 => "ExtraLight",
        300 => "Light",
        400 => "Normal",
        500 => "Medium",
        600 => "SemiBold",
        700 => "Bold",
        800 => "ExtraBold",
        900 => "Black",
        // Compose clamps out-of-range values itself; a weight outside 1..=1000
        // is not a weight, so it is left to the drop report rather than
        // silently coerced.
        other if (1..=1000).contains(&other) => {
            return Some(format!("FontWeight({other})"));
        }
        _ => return None,
    };
    Some(format!("FontWeight.{named}"))
}
/// The named arguments an authored `text-align` and `gap` become, for the
/// composable actually being emitted (#14804, #14839).
///
/// This is one function rather than two because on a `Row` the two properties
/// COLLIDE: both want `horizontalArrangement`, and emitting it twice is a
/// duplicate named argument that does not compile. Compose's own answer is the
/// two-argument `Arrangement.spacedBy(space, alignment)`, so the collision has
/// a real resolution rather than a precedence rule -- but only if one place
/// decides both. Split across two functions, neither could see the other.
///
/// | composable | `text-align` | `gap` |
/// |------------|--------------|-------|
/// | `Box`      | `contentAlignment = Alignment.CenterStart/Center/CenterEnd` | dropped -- a Box stacks its children and has no arrangement, so a gap there is meaningless rather than unsupported |
/// | `Column`   | `horizontalAlignment = Alignment.Start/CenterHorizontally/End` | `verticalArrangement` -- different axes, no collision |
/// | `Row`      | `horizontalArrangement = Arrangement.Start/Center/End` | `horizontalArrangement` -- SAME axis, folded together |
///
/// Before #14839 `contentAlignment` was emitted whatever the composable was,
/// so `text-align` on a `Row` produced `Row(contentAlignment = ..)` --
/// `contentAlignment` is Box-only and the Kotlin did not compile. Nothing
/// caught it because no shipped package authors `text-align` on a Row; it was
/// latent rather than absent.
/// The Row/Column/Box arguments an authored part contributes (#14834).
///
/// Two authored properties can want the same argument slot, and Compose
/// cannot express either pair, so each collision is resolved explicitly
/// rather than by whichever branch runs last:
///
/// **`gap` vs `justify-content`** -- both want the arrangement slot.
/// `Arrangement.spacedBy(n.dp, alignment)` takes an *Alignment*, while
/// `SpaceBetween`/`SpaceAround`/`SpaceEvenly` are *Arrangements*: they do
/// not compose. When `justify-content` resolves to a plain start/center/end
/// the gap still folds in through `spacedBy`, so nothing is lost. Only the
/// DISTRIBUTING values displace the gap, and they do so because an
/// arrangement that already decides the spacing makes a fixed gap
/// contradictory rather than additive.
///
/// **`align` (from `text-align`) vs `align-items` on a Column** -- both
/// want `horizontalAlignment`. `align-items` wins: it is the explicit
/// cross-axis property, where `align` is a text property being borrowed
/// for layout.
fn container_arrangement_arguments(
    composable: &str,
    align: Option<&str>,
    gap: Option<&str>,
    justify_content: Option<&str>,
    align_items: Option<&str>,
) -> Vec<String> {
    let mut out = Vec::new();

    // Main axis. `justify-content` owns the arrangement slot when it
    // resolves; otherwise the legacy `align`/`gap` handling is unchanged.
    let justify = justify_content.and_then(justify_arrangement);
    let axis = match composable {
        "Row" => Some("horizontalArrangement"),
        "Column" => Some("verticalArrangement"),
        _ => None,
    };
    match (justify, axis) {
        (Some((arrangement, distributes)), Some(axis)) => {
            if distributes || gap.is_none() {
                out.push(format!("{axis} = {arrangement}"));
            } else {
                // Non-distributing: the gap survives, carrying the alignment.
                let alignment = match (composable, arrangement) {
                    ("Row", "Arrangement.Start") => "Alignment.Start",
                    ("Row", "Arrangement.Center") => "Alignment.CenterHorizontally",
                    ("Row", _) => "Alignment.End",
                    (_, "Arrangement.Start") => "Alignment.Top",
                    (_, "Arrangement.Center") => "Alignment.CenterVertically",
                    (_, _) => "Alignment.Bottom",
                };
                let gap = gap.unwrap_or("0");
                out.push(format!(
                    "{axis} = Arrangement.spacedBy({gap}.dp, {alignment})"
                ));
            }
        }
        _ => {
            // No usable `justify-content`. Legacy handling, except that on a
            // Column `align-items` claims `horizontalAlignment` below, so the
            // borrowed `text-align` must not also emit it -- collision (b).
            let legacy_align = if composable == "Column"
                && align_items
                    .and_then(|v| cross_axis_alignment(v, composable))
                    .is_some()
            {
                None
            } else {
                align
            };
            out.extend(container_alignment_arguments_legacy(
                composable,
                legacy_align,
                gap,
            ));
        }
    }

    // Cross axis -- a DIFFERENT slot from the arrangement, so it composes
    // with the main axis rather than competing with it. This is the half the
    // first version of this function got wrong: routing `align-items`
    // through the legacy `align` path put it on the MAIN axis on a Row.
    if let Some(cross) = align_items.and_then(|v| cross_axis_alignment(v, composable)) {
        let slot = match composable {
            "Row" => "verticalAlignment",
            "Column" => "horizontalAlignment",
            _ => return out,
        };
        out.push(format!("{slot} = {cross}"));
    }

    out
}

fn container_alignment_arguments_legacy(
    composable: &str,
    align: Option<&str>,
    gap: Option<&str>,
) -> Vec<String> {
    let mut out = Vec::new();
    match composable {
        "Box" => {
            if let Some(a) = align {
                let v = match a {
                    "start" => "Alignment.CenterStart",
                    "center" => "Alignment.Center",
                    _ => "Alignment.CenterEnd",
                };
                out.push(format!("contentAlignment = {v}"));
            }
        }
        "Column" => {
            if let Some(a) = align {
                let v = match a {
                    "start" => "Alignment.Start",
                    "center" => "Alignment.CenterHorizontally",
                    _ => "Alignment.End",
                };
                out.push(format!("horizontalAlignment = {v}"));
            }
            if let Some(gap) = gap {
                out.push(format!(
                    "verticalArrangement = Arrangement.spacedBy({gap}.dp)"
                ));
            }
        }
        "Row" => match (align, gap) {
            (Some(a), Some(gap)) => {
                let v = match a {
                    "start" => "Alignment.Start",
                    "center" => "Alignment.CenterHorizontally",
                    _ => "Alignment.End",
                };
                out.push(format!(
                    "horizontalArrangement = Arrangement.spacedBy({gap}.dp, {v})"
                ));
            }
            (Some(a), None) => {
                let v = match a {
                    "start" => "Arrangement.Start",
                    "center" => "Arrangement.Center",
                    _ => "Arrangement.End",
                };
                out.push(format!("horizontalArrangement = {v}"));
            }
            (None, Some(gap)) => {
                out.push(format!(
                    "horizontalArrangement = Arrangement.spacedBy({gap}.dp)"
                ));
            }
            (None, None) => {}
        },
        _ => {}
    }
    out
}

/// Whether the container arguments carry `name` on EVERY composable the
/// part is used on.
///
/// "Every" matters: a part shared between a Row and a `Text` is genuinely
/// dropped on the `Text`, and saying otherwise would hide a real loss. The
/// reporter keeps such a part in the report.
fn container_argument_covers(name: &str, on: &BTreeSet<&'static str>) -> bool {
    let carried_by = |composable: &str| match name {
        // Main-axis distribution: an arrangement slot, which only the
        // linear containers have.
        "justify-content" => matches!(composable, "Row" | "Column"),
        // Cross-axis alignment: `verticalAlignment` on a Row,
        // `horizontalAlignment` on a Column, `contentAlignment` on a Box.
        "align-items" | "align" => matches!(composable, "Row" | "Column" | "Box"),
        // #14836 — only the linear containers have a wrapping equivalent.
        // A Box stacks its children, so wrapping is meaningless there and
        // the property stays reported.
        "flex-wrap" => matches!(composable, "Row" | "Column"),
        _ => false,
    };
    !on.is_empty() && on.iter().all(|c| carried_by(c))
}

/// Map an authored `justify-content` value to a Compose arrangement.
///
/// The distributing values are the reason `gap` and `justify-content`
/// cannot both be honoured: `Arrangement.spacedBy(n.dp, alignment)` takes
/// an *Alignment*, while `SpaceBetween` and friends are *Arrangements*.
/// See `container_alignment_arguments` for which one wins.
fn justify_arrangement(value: &str) -> Option<(&'static str, bool)> {
    // (arrangement, distributes) -- `distributes` marks the values that
    // already decide the spacing, and so displace an authored `gap`.
    match value {
        "flex-start" | "start" => Some(("Arrangement.Start", false)),
        "center" => Some(("Arrangement.Center", false)),
        "flex-end" | "end" => Some(("Arrangement.End", false)),
        "space-between" => Some(("Arrangement.SpaceBetween", true)),
        "space-around" => Some(("Arrangement.SpaceAround", true)),
        "space-evenly" => Some(("Arrangement.SpaceEvenly", true)),
        _ => None,
    }
}

/// Map an authored `align-items` / `align` value to a cross-axis alignment.
fn cross_axis_alignment(value: &str, composable: &str) -> Option<&'static str> {
    let centered = matches!(value, "center" | "center-vertical" | "center-horizontal");
    match composable {
        "Row" => Some(if centered {
            "Alignment.CenterVertically"
        } else if matches!(value, "flex-start" | "start") {
            "Alignment.Top"
        } else if matches!(value, "flex-end" | "end") {
            "Alignment.Bottom"
        } else {
            return None;
        }),
        "Column" => Some(if centered {
            "Alignment.CenterHorizontally"
        } else if matches!(value, "flex-start" | "start") {
            "Alignment.Start"
        } else if matches!(value, "flex-end" | "end") {
            "Alignment.End"
        } else {
            return None;
        }),
        _ => None,
    }
}

/// The container composable a layout tag lowers to, for the tags whose
/// arrangement/alignment arguments depend on it.
///
/// `Box` lowers to `Column` and `Stack` to `Box` (UI60) -- the pair that
/// reads backwards until you know that Compose's `Box` is the z-stack.
/// Returns `None` for anything that is not one of these containers, which
/// is the honest answer for a `Text` or a `HostButton`: they have no
/// arrangement slot at all.
fn container_composable_for_tag(tag: &str) -> Option<&'static str> {
    match tag {
        "Column" => Some("Column"),
        "Row" => Some("Row"),
        "Box" => Some("Column"),
        "Stack" => Some("Box"),
        _ => None,
    }
}

/// Every container composable each part is used on, keyed by part name.
///
/// The drop reporter needs this because whether a property is really
/// dropped depends on the composable: `justify-content` reaches
/// `horizontalArrangement` on a Row and `verticalArrangement` on a Column,
/// but a `Text` has no such slot. Reporting per part name alone can only
/// answer that question by guessing (#14834, #14843).
///
/// A part may be used on more than one node -- and on nodes of different
/// tags -- so this collects a SET rather than a single answer. A property
/// that lowers on one of them and not another is genuinely half-dropped,
/// and the caller has to decide; collapsing to one composable here would
/// hide that.
/// UI59 -- the one answer to "do this node's children sit in RowScope?"
///
/// The emitter passes this down as `in_row_scope`; the drop reporter has
/// to derive it by walking. When those were two separate notions they
/// disagreed, and the disagreement was silent in the dangerous direction:
/// the reporter un-reported seven parts where the emitter had guarded
/// only six.
///
/// The cause was `flex-wrap`. A `Row` that wraps is emitted as a
/// `FlowRow`, and a FlowRow's children are NOT RowScope children -- the
/// emitter knows because it compares the flow-wrapped composable, and the
/// first reporter walk compared the raw tag. Both callers now ask here.
fn row_scoped_children(node: &LayoutNode, part_styles: &PartStyleMap) -> bool {
    container_composable_for_tag(&node.tag)
        .map(|composable| flow_wrapped_composable(node, part_styles, composable) == "Row")
        .unwrap_or(false)
}

/// UI59 -- parts the emitter will width-guard: a direct RowScope child
/// authoring `flex-shrink: 0` and no `flex-grow` (a weight wins).
///
/// Asks exactly what the guard at the emission site asks, via the same
/// [`row_scoped_children`] and [`compose_flex_shrink_zero`].
fn parts_width_guarded(root: &LayoutNode, part_styles: &PartStyleMap) -> HashSet<String> {
    fn walk(
        node: &LayoutNode,
        in_row_scope: bool,
        part_styles: &PartStyleMap,
        out: &mut HashSet<String>,
    ) {
        // UI59 §4 -- leaves are in the set too now: the floor reaches them
        // through their own writers, which read `is_width_guarded`.
        if in_row_scope {
            if let Some(part) = node.part_name.as_deref() {
                // UI59 §4 -- the floor is universal now, so membership no
                // longer depends on `flex-shrink`. It still depends on the
                // two things the emitter checks: a weight opts out, and the
                // guard lives in `emit_container`, so a LEAF never gets it.
                let weighted = part_styles
                    .get(part)
                    .map(|props| compose_row_weight(props).is_some())
                    .unwrap_or(false);
                if !weighted {
                    out.insert(part.to_string());
                }
            }
        }
        // `For`/`If`/`Else` are meta-primitives: they emit no container of
        // their own, so a node inside a `For` inside a `Row` IS still a
        // RowScope child, and the emitter treats it as one. Omitting this
        // silently dropped `board-col`'s guard.
        let row_here = match node.tag.as_str() {
            "For" | "If" | "Else" => in_row_scope,
            _ => row_scoped_children(node, part_styles),
        };
        for child in &node.children {
            walk(child, row_here, part_styles, out);
        }
    }
    let mut out = HashSet::new();
    walk(root, false, part_styles, &mut out);
    out
}

/// Leaf controls (`HostInput`, `Input`, `HostButton`) whose part authors
/// `width: 100%` and which never sit directly in a RowScope.
///
/// A container already fills its parent by default (#14795), so `100%` on a
/// `Column` changes nothing. A leaf control does not: `BasicTextField` and
/// `Button` wrap their content, and `px_or_none` has no pixel value to give
/// a percentage, so an authored `width: 100%` was silently lost. DraftEditor's
/// fields measured 120px wide in a 750px editor.
///
///   part draft-editor-title { width : 100% ; }
///   HostInput [ draft-editor-title ] ( … )     // in a Column
///     → BasicTextField(…, modifier = Modifier.fillMaxWidth()…)
///
/// Inside a Row `fillMaxWidth()` would take the whole Row before its siblings
/// are measured (the reason `compose_row_weight` exists), so a part used in
/// a RowScope even once is left out. Collected as a SET over every node that
/// uses the part, like [`parts_width_guarded`]: half-applying would render
/// the same part two ways.
fn parts_filling_width(root: &LayoutNode, part_styles: &PartStyleMap) -> HashSet<String> {
    fn walk(
        node: &LayoutNode,
        in_row_scope: bool,
        part_styles: &PartStyleMap,
        outside: &mut HashSet<String>,
        inside: &mut HashSet<String>,
    ) {
        if matches!(node.tag.as_str(), "HostInput" | "Input" | "HostNumberInput" | "HostButton") {
            if let Some(part) = node.part_name.as_deref() {
                let full = part_styles
                    .get(part)
                    .map(|props| {
                        props
                            .iter()
                            .any(|prop| prop.name == "width" && prop.value.trim() == "100%")
                    })
                    .unwrap_or(false);
                if full {
                    if in_row_scope {
                        inside.insert(part.to_string());
                    } else {
                        outside.insert(part.to_string());
                    }
                }
            }
        }
        // Same scope rule as `parts_width_guarded`: meta-primitives emit no
        // container, so their children keep the enclosing scope.
        let row_here = match node.tag.as_str() {
            "For" | "If" | "Else" => in_row_scope,
            _ => row_scoped_children(node, part_styles),
        };
        for child in &node.children {
            walk(child, row_here, part_styles, outside, inside);
        }
    }
    let mut outside = HashSet::new();
    let mut inside = HashSet::new();
    walk(root, false, part_styles, &mut outside, &mut inside);
    outside.retain(|part| !inside.contains(part));
    outside
}

/// Leaf parts (`Text`, and the `HostInput` / `Input` / `HostButton`
/// controls) that sit directly in a RowScope and author a percentage width,
/// mapped to the `weight` that percentage becomes there.
///
/// A container in a Row already gets its weight from `emit_container`; a
/// leaf has no `in_row_scope` of its own, so the answer is
/// precomputed here from the same scope rule as [`parts_width_guarded`] (and
/// that set leaves these parts out, because [`compose_row_weight`] is `Some`
/// for them -- a weighted child absorbs slack instead of holding width).
///
///   Row [ calendar-dow ] {
///     Text [ calendar-dow-sun ] ( content : "Sun" )   // width "14.2857%"
///     …                                               // ×7
///   }
///     → Text("Sun", modifier = Modifier.weight(0.142857f), …) ×7
///
/// Before, the seven names measured to their text and sat packed at the
/// Row's start ("SunMonTueWedThuFriSat") above a seven-column grid. The
/// controls had the same gap: Journal's search field, `width: 100%` in a
/// Row beside *Clear*, stayed at its intrinsic ~120px in a 276px pane
///
///   Row [ search-bar ] {
///     HostInput [ search-input ] ( … )     // width "100%"
///     HostButton [ search-clear ] ( … )    // no width
///   }
///     → BasicTextField(…, modifier = Modifier.weight(1f)…)
///
/// so the field takes what Clear leaves (one weighted child takes all the
/// slack, which is what a CSS `100%` in a flex row ends up doing). A part
/// that is also used outside a Row is left out: `weight` does not resolve
/// outside RowScope, and half-applying would render one part two ways.
fn leaf_parts_row_weighted(root: &LayoutNode, part_styles: &PartStyleMap) -> HashMap<String, String> {
    fn walk(
        node: &LayoutNode,
        in_row_scope: bool,
        part_styles: &PartStyleMap,
        weighted: &mut HashMap<String, String>,
        outside: &mut HashSet<String>,
    ) {
        if matches!(node.tag.as_str(), "Text" | "HostInput" | "Input" | "HostNumberInput" | "HostButton") {
            if let Some(part) = node.part_name.as_deref() {
                if !in_row_scope {
                    outside.insert(part.to_string());
                } else if let Some(weight) = part_styles
                    .get(part)
                    .and_then(|props| percent_width_fraction(props))
                    .map(kotlin_fraction)
                {
                    weighted.insert(part.to_string(), weight);
                }
            }
        }
        let row_here = match node.tag.as_str() {
            "For" | "If" | "Else" => in_row_scope,
            _ => row_scoped_children(node, part_styles),
        };
        for child in &node.children {
            walk(child, row_here, part_styles, weighted, outside);
        }
    }
    let mut weighted = HashMap::new();
    let mut outside = HashSet::new();
    walk(root, false, part_styles, &mut weighted, &mut outside);
    weighted.retain(|part, _| !outside.contains(part));
    weighted
}

/// The `TextAlign` a part's own base `text-align` becomes on a `Text`, or
/// `None` for no (or an unknown) value. Quotes are tolerated, as the
/// packages author both `center` and `"center"`.
fn text_align_expr(props: &[StyleProp]) -> Option<&'static str> {
    let value = props.iter().rev().find(|prop| prop.name == "text-align")?;
    match value.value.trim().trim_matches('"').trim() {
        "left" | "start" => Some("TextAlign.Start"),
        "center" => Some("TextAlign.Center"),
        "right" | "end" => Some("TextAlign.End"),
        _ => None,
    }
}

/// `Text` parts that author `text-align`, mapped to the `TextAlign` it
/// becomes, and the subset that must also fill their parent's width.
///
/// `textAlign` aligns the text inside the `Text`'s own box, which wraps its
/// content, so on its own it moves nothing. On the web the same text sits in
/// a flex item that is as wide as its share of a Row (`weight`, see
/// [`leaf_parts_row_weighted`]) or, in a Column, stretched to the Column's
/// width (`align-items` defaults to `stretch`). The Row case already has its
/// width; the Column case is given it with `fillMaxWidth()`:
///
///   part calendar-dow-sun { width : "14.2857%" ; text-align : "center" ; }
///     → Text("Sun", modifier = Modifier.weight(0.142857f), …,
///            textAlign = TextAlign.Center)
///   part empty-title { text-align : center ; }          // in a Column
///     → Text("No tasks", modifier = Modifier.fillMaxWidth(), …,
///            textAlign = TextAlign.Center)
///
/// Only `center` and `end` fill: `start` is where the text already sits. A
/// part that authors its own `width` / `min-width` / `max-width` never fills
/// either: Calendar's today badge is a 21px pill (`width : 21`) whose number
/// is centred inside it, not a bar across the cell. A part used in a
/// RowScope even once never fills (`fillMaxWidth()` would
/// take the whole Row before its siblings measure), the rule
/// [`parts_filling_width`] uses for controls.
fn text_parts_aligned(
    root: &LayoutNode,
    part_styles: &PartStyleMap,
) -> (HashMap<String, &'static str>, HashSet<String>) {
    fn walk(
        node: &LayoutNode,
        in_row_scope: bool,
        part_styles: &PartStyleMap,
        aligned: &mut HashMap<String, &'static str>,
        outside: &mut HashSet<String>,
        inside: &mut HashSet<String>,
    ) {
        if node.tag == "Text" {
            if let Some(part) = node.part_name.as_deref() {
                let props = part_styles.get(part);
                if let Some(align) = props.and_then(|props| text_align_expr(props)) {
                    let sized = props.is_some_and(|props| {
                        props
                            .iter()
                            .any(|prop| matches!(prop.name.as_str(), "width" | "min-width" | "max-width"))
                    });
                    aligned.insert(part.to_string(), align);
                    if in_row_scope {
                        inside.insert(part.to_string());
                    } else if align != "TextAlign.Start" && !sized {
                        outside.insert(part.to_string());
                    }
                }
            }
        }
        let row_here = match node.tag.as_str() {
            "For" | "If" | "Else" => in_row_scope,
            _ => row_scoped_children(node, part_styles),
        };
        for child in &node.children {
            walk(child, row_here, part_styles, aligned, outside, inside);
        }
    }
    let mut aligned = HashMap::new();
    let mut outside = HashSet::new();
    let mut inside = HashSet::new();
    walk(root, false, part_styles, &mut aligned, &mut outside, &mut inside);
    outside.retain(|part| !inside.contains(part));
    (aligned, outside)
}

fn part_container_composables(root: &LayoutNode) -> HashMap<String, BTreeSet<&'static str>> {
    fn walk(node: &LayoutNode, out: &mut HashMap<String, BTreeSet<&'static str>>) {
        if let (Some(part), Some(composable)) = (
            node.part_name.as_deref(),
            container_composable_for_tag(&node.tag),
        ) {
            out.entry(part.to_string()).or_default().insert(composable);
        }
        for child in &node.children {
            walk(child, out);
        }
    }
    let mut out = HashMap::new();
    walk(root, &mut out);
    out
}

/// Upgrade `Row`/`Column` to their wrapping equivalent when the part
/// authors `flex-wrap: wrap` (#14836).
///
/// Applied in the two functions that WRITE a container opener rather than
/// at the two that CHOOSE the name, because the emitter has both: the
/// `match node.tag` in `emit_node` and `root_container_context` each pick a
/// composable, and `emit_container` and `emit_container_frame` each write
/// one. Patching a decision point covers only the callers that route
/// through it -- the first attempt at this patched `emit_container_frame`
/// and `root_container_context`, and a plain root `Row` still emitted
/// `Row(` because it goes through `emit_container`. The writers are the
/// last common point, so covering both cannot miss a path.
///
/// `root_container_context`'s comment calling itself "the SECOND place a
/// primitive picks its composable" undercounts: with the two writers and
/// the hardcoded `Row(` in `emit_host_checkbox`/`emit_host_radio` there are
/// six sites in total.
fn flow_wrapped_composable<'a>(
    node: &LayoutNode,
    part_styles: &PartStyleMap,
    composable: &'a str,
) -> &'a str {
    if !part_wants_flow_wrap(node, part_styles) {
        return composable;
    }
    match composable {
        "Row" => "FlowRow",
        "Column" => "FlowColumn",
        // A Box stacks its children; wrapping is meaningless there, so the
        // property stays reported as dropped.
        other => other,
    }
}

/// `_MosaicWrapRow` in place of `FlowRow` for a qualifying wrapping Row
/// ([`wrap_rows_and_items`]); otherwise the composable unchanged.
fn wrap_row_composable<'a>(node: &LayoutNode, part_styles: &PartStyleMap, composable: &'a str) -> &'a str {
    let wraps = node
        .part_name
        .as_deref()
        .is_some_and(|part| part_styles.is_wrap_row(part));
    if composable == "FlowRow" && wraps { "_MosaicWrapRow" } else { composable }
}

/// Whether a part authors `flex-wrap: wrap`.
fn part_wants_flow_wrap(node: &LayoutNode, part_styles: &PartStyleMap) -> bool {
    let Some(part) = node.part_name.as_deref() else {
        return false;
    };
    part_styles
        .get(part)
        .map(|props| {
            props
                .iter()
                .any(|prop| prop.name == "flex-wrap" && prop.value.trim() == "wrap")
        })
        .unwrap_or(false)
}

/// Whether any container authors a percentage width below 100, so the file
/// needs [`emit_fill_fraction_helper`]. Looked up the same way
/// [`container_default_fill`] decides, so the helper is present exactly
/// when a call to it can be emitted.
fn layout_uses_fill_fraction(node: &LayoutNode, part_styles: &PartStyleMap) -> bool {
    let wrap_item = node
        .part_name
        .as_deref()
        .is_some_and(|part| part_styles.wrap_item_fraction(part).is_some());
    (container_composable_for_tag(&node.tag).is_some()
        && !wrap_item
        && node
            .part_name
            .as_deref()
            .and_then(|part| part_styles.get(part))
            .and_then(|props| percent_width_fraction(props))
            .is_some_and(|fraction| fraction < 1.0))
        || node
            .children
            .iter()
            .any(|child| layout_uses_fill_fraction(child, part_styles))
}

/// `_mosaicFillFraction(f)`: `fillMaxWidth(f)`, but FLOORED.
///
/// Compose's `fillMaxWidth(f)` rounds `maxWidth * f` to the nearest pixel.
/// For Calendar's seven `14.2857%` cells in a 984px FlowRow that is 141px
/// each, 987px a line, so the seventh wrapped and the month rendered six
/// columns wide. Flooring gives 140px, 980px a line: seven fit, and at most
/// six pixels are left at the end, never an overflow. An unbounded width
/// (inside a horizontal scroll) has nothing to take a fraction of, so the
/// child is measured as it was.
fn emit_fill_fraction_helper() -> String {
    "private fun Modifier._mosaicFillFraction(fraction: Float): Modifier =
    this.layout { measurable, constraints ->
        val bounded = if (constraints.hasBoundedWidth) {
            val width = kotlin.math.floor(constraints.maxWidth * fraction).toInt()
                .coerceIn(constraints.minWidth, constraints.maxWidth)
            constraints.copy(minWidth = width, maxWidth = width)
        } else {
            constraints
        }
        val placeable = measurable.measure(bounded)
        layout(placeable.width, placeable.height) { placeable.place(0, 0) }
    }
"
    .to_string()
}

/// `_MosaicWrapRow`: CSS `flex-wrap: wrap` with the default
/// `align-items: stretch`, for rows whose items are all sized as a fraction
/// of the row ([`wrap_rows_and_items`]).
///
/// `FlowRow` cannot do this. Its items keep their own heights, so Calendar's
/// week with an event was ragged: the event's day ran ~55px below its
/// neighbours, whose borders stopped at their 96px `min-height`. The obvious
/// `fillMaxRowHeight()` measures an item against the line's *remaining*
/// width, which collapsed the fraction-width cells into one line (see
/// `lessons.d/compose-flowrow-measures-fillmaxrowheight-…`).
///
/// This layout measures each item exactly once, as Compose requires:
///
///   width   = floor(rowWidth * fraction), from the item's parent data,
///             not from any measurement;
///   lines   break when the next width would overflow the row;
///   height  of a line = the tallest item's `maxIntrinsicHeight(width)`,
///             an intrinsic query, not a measurement;
///   measure each item at `Constraints.fixed(width, lineHeight)`.
///
/// Names are fully qualified so the helper needs no imports of its own.
fn emit_wrap_row_helper() -> String {
    "private class _MosaicWrapItemData(val fraction: Float) : androidx.compose.ui.layout.ParentDataModifier {
    override fun androidx.compose.ui.unit.Density.modifyParentData(parentData: Any?): Any? = this@_MosaicWrapItemData
}

private fun Modifier._mosaicWrapItem(fraction: Float): Modifier = this.then(_MosaicWrapItemData(fraction))

@Composable
private fun _MosaicWrapRow(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    androidx.compose.ui.layout.Layout(content = content, modifier = modifier) { measurables, constraints ->
        val rowWidth = if (constraints.hasBoundedWidth) constraints.maxWidth else 0
        val widths = measurables.map { measurable ->
            val fraction = (measurable.parentData as? _MosaicWrapItemData)?.fraction ?: 1f
            kotlin.math.floor(rowWidth * fraction).toInt().coerceIn(0, rowWidth)
        }
        val lineOf = IntArray(measurables.size)
        val lineHeights = mutableListOf<Int>()
        var used = 0
        var tallest = 0
        measurables.forEachIndexed { index, measurable ->
            if (used > 0 && used + widths[index] > rowWidth) {
                lineHeights.add(tallest)
                used = 0
                tallest = 0
            }
            lineOf[index] = lineHeights.size
            used += widths[index]
            tallest = maxOf(tallest, measurable.maxIntrinsicHeight(widths[index]))
        }
        if (measurables.isNotEmpty()) lineHeights.add(tallest)
        val placeables = measurables.mapIndexed { index, measurable ->
            measurable.measure(androidx.compose.ui.unit.Constraints.fixed(widths[index], lineHeights[lineOf[index]]))
        }
        val maxHeight = if (constraints.hasBoundedHeight) constraints.maxHeight else Int.MAX_VALUE
        val height = lineHeights.sum().coerceIn(constraints.minHeight, maxHeight)
        layout(rowWidth, height) {
            var x = 0
            var y = 0
            var line = 0
            placeables.forEachIndexed { index, placeable ->
                if (lineOf[index] != line) {
                    y += lineHeights[line]
                    line = lineOf[index]
                    x = 0
                }
                placeable.place(x, y)
                x += placeable.width
            }
        }
    }
}
"
    .to_string()
}

/// Wrapping Rows that lower to [`emit_wrap_row_helper`]'s `_MosaicWrapRow`,
/// and their item parts mapped to the Kotlin fraction each takes.
///
/// Only the case `FlowRow` gets wrong and this layout gets right: a wrapping
/// Row with no `gap` / `row-gap` / `column-gap` / `justify-content` /
/// `align-items` / `text-align` of its own (the helper takes no arrangement),
/// whose direct children (through `For` / `If` / `Else`) are ALL containers
/// with a percentage width below 100% and no `height`. Anything else keeps
/// `FlowRow`. An item part used anywhere outside such a row disqualifies the
/// whole set, because `_mosaicWrapItem` means nothing elsewhere and the part
/// would render two ways.
fn wrap_rows_and_items(
    root: &LayoutNode,
    part_styles: &PartStyleMap,
) -> (HashSet<String>, HashMap<String, String>) {
    fn children_through_meta(node: &LayoutNode) -> Vec<&LayoutNode> {
        let mut out = Vec::new();
        for child in &node.children {
            if matches!(child.tag.as_str(), "For" | "If" | "Else") {
                out.extend(children_through_meta(child));
            } else {
                out.push(child);
            }
        }
        out
    }
    fn row_qualifies(node: &LayoutNode, part_styles: &PartStyleMap) -> Option<Vec<(String, String)>> {
        if node.tag != "Row" || !part_wants_flow_wrap(node, part_styles) {
            return None;
        }
        let props = part_styles.get(node.part_name.as_deref()?)?;
        let arranged = props.iter().any(|prop| {
            matches!(
                prop.name.as_str(),
                "gap" | "row-gap" | "column-gap" | "justify-content" | "align-items" | "text-align"
            )
        });
        if arranged {
            return None;
        }
        let children = children_through_meta(node);
        if children.is_empty() {
            return None;
        }
        let mut items = Vec::new();
        for child in children {
            container_composable_for_tag(&child.tag)?;
            let part = child.part_name.as_deref()?;
            let props = part_styles.get(part)?;
            if props.iter().any(|prop| prop.name == "height") {
                return None;
            }
            let fraction = percent_width_fraction(props).filter(|f| *f < 1.0)?;
            items.push((part.to_string(), kotlin_fraction(fraction)));
        }
        Some(items)
    }
    fn walk(
        node: &LayoutNode,
        in_wrap_row: bool,
        part_styles: &PartStyleMap,
        rows: &mut HashSet<String>,
        items: &mut HashMap<String, String>,
        outside: &mut HashSet<String>,
    ) {
        if !in_wrap_row {
            if let Some(part) = node.part_name.as_deref() {
                outside.insert(part.to_string());
            }
        }
        let qualifies = row_qualifies(node, part_styles);
        if let Some(found) = &qualifies {
            if let Some(part) = node.part_name.as_deref() {
                rows.insert(part.to_string());
            }
            items.extend(found.iter().cloned());
        }
        let here = match node.tag.as_str() {
            "For" | "If" | "Else" => in_wrap_row,
            _ => qualifies.is_some(),
        };
        for child in &node.children {
            walk(child, here, part_styles, rows, items, outside);
        }
    }
    let mut rows = HashSet::new();
    let mut items = HashMap::new();
    let mut outside = HashSet::new();
    walk(root, false, part_styles, &mut rows, &mut items, &mut outside);
    if items.keys().any(|part| outside.contains(part)) {
        return (HashSet::new(), HashMap::new());
    }
    (rows, items)
}

/// Whether any part in this layout authors `flex-wrap: wrap`, and so
/// whether the file needs the `FlowRow` imports and opt-in (#14836).
fn layout_uses_flow_wrap(node: &LayoutNode, part_styles: &PartStyleMap) -> bool {
    (matches!(node.tag.as_str(), "Row" | "Column")
        && part_wants_flow_wrap(node, part_styles))
        || node
            .children
            .iter()
            .any(|child| layout_uses_flow_wrap(child, part_styles))
}

/// One authored style property that Compose lowering discards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DroppedStyleProperty {
    pub part: String,
    pub name: String,
    pub value: String,
    pub reason: String,
}

/// Every property, across every part of `style`, that Compose lowering drops.
///
/// Derived by running the real lowering over each part's base props and
/// collecting what its `match` did not handle — not by diffing against a list
/// of "properties Compose supports". A hand-maintained list is wrong the first
/// time someone adds an arm and forgets the list, and #12022 exists precisely
/// because nobody notices that kind of drift.
///
/// Until this existed, Compose reported nothing, so an empty
/// `styleDegradations` meant "nobody looked" rather than "nothing was lost".
/// TaskApp alone drops 43 distinct properties this way (#14810), including 318
/// `border-radius` and 48 `font-weight` — every rounded corner square, every
/// weight flattened — while the strict `native-complete` profile passed.
pub fn dropped_style_properties(style: &StyleDef) -> Vec<DroppedStyleProperty> {
    dropped_style_properties_in_layout(style, None)
}

/// [`dropped_style_properties`], told which composable each part sits on.
///
/// Whether a property is dropped is not a function of its name alone.
/// `justify-content` reaches `horizontalArrangement` on a Row and
/// `verticalArrangement` on a Column, and has nowhere to go on a `Text` --
/// so a reporter that sees only `&StyleDef` has to answer per name and is
/// wrong on one of those cases whichever way it answers (#14834, #14843).
///
/// Passing `None` keeps the old name-only behaviour for callers that
/// genuinely have no layout (a stylesheet linted on its own).
pub fn dropped_style_properties_in_layout(
    style: &StyleDef,
    layout_root: Option<&LayoutNode>,
) -> Vec<DroppedStyleProperty> {
    let composables = layout_root.map(part_container_composables);
    // UI59 -- a part the emitter width-guards is NOT a dropped
    // `flex-shrink`. Derived from the same predicate the guard uses, so
    // the two cannot drift; without the layout we cannot tell and fall
    // back to reporting, which is the safe direction.
    let guarded = layout_root.map(|root| {
        // Slots only populate the slot-state index, which neither
        // `flow_wrapped_composable` nor the guard predicate reads.
        let mut part_styles = build_part_style_map(style, &[]);
        part_styles.resolve_width_guards(root);
        part_styles.width_guarded
    });
    let mut out = Vec::new();
    for part in &style.parts {
        let built = compose_box_style(&part.base, &[], None, 0, None);
        for (name, value) in built.dropped {
            if lowered_solid_per_edge_style(&part.base, &name, &value) {
                continue;
            }
            // The web-facing CSS shadow and the portable elevation token are
            // authored together. A supported elevation tier already emits
            // equivalent native depth, so its non-inset CSS companion is not
            // a genuine style drop. Inset shadows are drawing effects rather
            // than elevation and remain explicit degradation debt.
            if name == "box-shadow"
                && !value.to_ascii_lowercase().contains("inset")
                && part_elevation_tier(&part.base).is_some()
            {
                continue;
            }
            // UI59 §4 -- the width floor is universal, so `flex-shrink: 0`
            // on a guarded part is honoured and is not a drop. A POSITIVE
            // value asks to shrink below content, which the floor refuses,
            // so it stays reported. Nothing in the repo authors one today,
            // but skipping on the property name alone would make the first
            // one silent.
            if name == "flex-shrink"
                && value.trim().trim_matches('"') == "0"
                && guarded
                    .as_ref()
                    .map(|set| set.contains(&part.name))
                    .unwrap_or(false)
            {
                continue;
            }
            // A property the container arguments now carry is not dropped on
            // the containers that carry it. Without the layout we cannot tell,
            // and fall back to reporting it -- over-reporting a drop is the
            // safer error, but only the layout makes the answer right.
            if let Some(map) = &composables {
                if let Some(on) = map.get(&part.name) {
                    if container_argument_covers(&name, on) {
                        continue;
                    }
                }
            }
            out.push(DroppedStyleProperty {
                reason: compose_drop_reason(&name).to_string(),
                part: part.name.clone(),
                name,
                value,
            });
        }
    }
    out
}

/// Why a property has no Compose lowering, in terms a reader can act on.
///
/// Generic text would make the report unreadable at the scale this reports at.
/// These are genuinely different problems: some are missing work on a modifier
/// that exists, some need the parent to lay out differently, and some have no
/// Compose concept at all.
fn compose_drop_reason(name: &str) -> &'static str {
    match name {
        "border-radius" => {
            "Compose clips corners with Modifier.clip(RoundedCornerShape(..)), which this emitter              does not yet apply — every rounded surface renders square"
        }
        "font-weight" => {
            "Text takes fontWeight as an argument rather than a modifier, so it has to be              threaded through the text style rather than the box chain"
        }
        "box-shadow" | "elevation" => {
            "Compose spells this Modifier.shadow(elevation, shape); it needs the shape the              border-radius work would also supply"
        }
        "flex-grow" | "flex-shrink" | "flex" => {
            "Compose distributes space with Modifier.weight inside a Row/Column scope, chosen at              the call site rather than applied to an already-built modifier chain"
        }
        "position" | "top" | "left" | "right" | "bottom" | "z-index" => {
            "Compose has no absolute positioning on a plain container; this needs a Box with              alignment or an offset chosen by the parent"
        }
        "display" | "flex-direction" | "flex-wrap" => {
            "Compose expresses this through the composable chosen (Row/Column/Box/FlowRow) rather              than through any argument or modifier on a built view"
        }
        "justify-content" | "align-items" | "align" => {
            // Deliberately NOT the same reason as `display`/`flex-direction`
            // above, though they were one arm until #14811. These three ARE
            // expressible: they are the `horizontalArrangement` /
            // `verticalAlignment` arguments of Row and Column -- the same
            // argument slot `gap` already reaches as `Arrangement.spacedBy`
            // (#14804). Calling that inexpressible would tell a future reader
            // the path does not exist when it is built and in use.
            "Compose takes this as a Row/Column ARGUMENT (horizontalArrangement /              verticalAlignment) -- the slot `gap` already uses -- but this emitter does not              thread it yet (#14834)"
        }
        "border-style" | "border-collapse" | "outline" => {
            "no Compose equivalent; Modifier.border takes a width, colour and shape only"
        }
        // UI79 -- be exact about what was and was not honoured. The edge IS
        // drawn (from its width and colour); only the dash pattern is lost.
        // The generic "no lowering yet" reason would tell a reader the whole
        // declaration vanished, which stopped being true when UI79 landed.
        n if per_edge_border_style(n) => {
            "the edge is drawn solid from its width and colour; Compose's drawRect has              no dash pattern, so only the style is lost (UI79 §3 rule 2)"
        }
        _ => "no Compose lowering in this emitter yet",
    }
}

/// The value half of [`part_elevation_tier`], split out so the drop reporter
/// can ask the SAME question the lowering asks (#14810).
///
/// Without this there were two lists: the lowering's, and the reporter's
/// implicit assumption that anything not in its `match` was discarded. That
/// made every handled `elevation` a false positive -- 16 reported dropped
/// against 16 `.shadow(..)` calls actually emitted. A drop report that cries
/// wolf is worse than none, because the real entries stop being read.
fn elevation_tier_for_value(value: &str) -> Option<ElevationTier> {
    match value.trim() {
        "raised" => Some(ElevationTier::Raised),
        "overlay" => Some(ElevationTier::Overlay),
        _ => None,
    }
}

/// An authored percentage `width` as a fraction of the parent, `0 < f <= 1`.
///
/// Mosaic styles spell it `width : 100% ;` or, when the number needs a
/// decimal point the lexer would otherwise split, `width : "14.2857%" ;`.
/// Both forms are read; anything that is not a finite percentage in
/// `(0, 100]` is `None` and keeps whatever the caller did before. The result
/// is a parsed `f64`, so what reaches the generated Kotlin is a number this
/// function printed ([`kotlin_fraction`]), never authored text.
fn percent_width_fraction(props: &[StyleProp]) -> Option<f64> {
    let prop = props.iter().rev().find(|prop| prop.name == "width")?;
    let value = prop.value.trim().trim_matches('"').trim();
    let percent = value.strip_suffix('%')?.trim().parse::<f64>().ok()?;
    // The floor is what `kotlin_fraction` can still print as non-zero: a
    // smaller value would round to `weight(0f)`, which Compose rejects at
    // composition with an IllegalArgumentException.
    (percent.is_finite() && (0.0001..=100.0).contains(&percent)).then_some(percent / 100.0)
}

/// Print a fraction for Kotlin, to six places: `0.142857`, `0.5`, `1`.
fn kotlin_fraction(fraction: f64) -> String {
    ((fraction * 1_000_000.0).round() / 1_000_000.0).to_string()
}

/// The fill a container outside a RowScope gets by default:
/// `fillMaxWidth()`, or `fillMaxWidth(f)` when its part authors a percentage
/// below 100.
///
/// Calendar's day cells are the case (`width : "14.2857%"`, 42 of them in a
/// wrapping Row, i.e. a `FlowRow`, whose children are NOT RowScope). With
/// the plain default every cell took the whole row, so the month rendered as
/// one column of 42 full-width cells. `fillMaxWidth(0.142857f)` is a fraction
/// of the FlowRow's width, which is what CSS means, so seven fit a line --
/// floored rather than rounded ([`emit_fill_fraction_helper`]).
fn container_default_fill(node: &LayoutNode, part_styles: &PartStyleMap) -> String {
    // A `_MosaicWrapRow` item: the row gives it its width, from this fraction.
    if let Some(fraction) = node
        .part_name
        .as_deref()
        .and_then(|part| part_styles.wrap_item_fraction(part))
    {
        return format!("_mosaicWrapItem({fraction}f)");
    }
    match node
        .part_name
        .as_deref()
        .and_then(|part| part_styles.get(part))
        .and_then(|props| percent_width_fraction(props))
    {
        Some(fraction) if fraction < 1.0 => {
            format!("_mosaicFillFraction({}f)", kotlin_fraction(fraction))
        }
        _ => "fillMaxWidth()".to_string(),
    }
}

/// The weight a `flex-grow` value resolves to, or `None` when it is unusable.
///
/// Split out so the drop reporter asks the SAME question the lowering asks
/// (#14810). Invalid, non-finite, zero and negative values stay intrinsic and
/// are therefore genuinely discarded; usable ones are consumed.
fn flex_grow_weight(value: &str) -> Option<String> {
    value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|v| v.to_string())
}

/// The modifier `HostScroll` prefixes onto a container's chain.
///
/// Shared by `emit_container` (the ordinary path) and `emit_container_frame`
/// (the split path). Keeping one source matters: when only `emit_container`
/// applied it, a `HostScroll` that got large enough to be SPLIT silently lost
/// its scrolling -- the generated file still carried the import, so nothing
/// looked wrong, and the viewport simply stopped scrolling (#14736).
fn host_scroll_modifier_prefix(node: &LayoutNode, chain_indent: usize) -> Option<String> {
    (node.tag == "HostScroll").then(|| {
        let cpad = " ".repeat(chain_indent);
        // The viewport bound comes first, and it is not decoration.
        //
        // `.verticalScroll` on its own leaves the container wrapping its
        // CONTENT, which is the wrong shape twice over. Scrolling only means
        // something against a bounded viewport -- a scroller sized to its own
        // content has nothing to scroll within. And whatever the content does
        // not cover stays unpainted: TaskApp rendered its whole UI into the top
        // ~250px of a 900px window and left the remaining two thirds WHITE, not
        // even the theme background (#14798).
        //
        // A scroll region fills the space it is given. That is what makes it a
        // viewport rather than a tall column that happens to have a scroll
        // modifier attached.
        // UI61 -- the axis. A vertical or two-axis viewport owns the space
        // it is given, hence `fillMaxSize()`. A horizontal-only viewport must
        // bound its scroll axis with `fillMaxWidth()` while keeping intrinsic
        // height. `fillMaxSize()` there consumes a Column's vertical budget
        // and measures every following sibling at zero height (#16949).
        //
        // Compose is the one backend where both axes compose as plain
        // modifier chaining, so `both` needs no nesting and no second
        // widget -- just two scroll modifiers and two scroll states.
        let axis = ScrollAxis::of(node);
        let viewport_bound = if axis == ScrollAxis::Horizontal {
            "fillMaxWidth()"
        } else {
            "fillMaxSize()"
        };
        let mut chain = format!("\n{cpad}.{viewport_bound}");
        if axis.scrolls_vertically() {
            chain.push_str(&format!("\n{cpad}.verticalScroll(rememberScrollState())"));
        }
        if axis.scrolls_horizontally() {
            chain.push_str(&format!("\n{cpad}.horizontalScroll(rememberScrollState())"));
        }
        chain
    })
}

/// UI61 -- does any `HostScroll` in this tree scroll horizontally?
///
/// Drives the `horizontalScroll` import. Walks the whole tree rather
/// than looking at the root, because a scroll viewport is usually nested
/// somewhere inside the layout, not at the top of it.
fn layout_scrolls_horizontally(node: &LayoutNode) -> bool {
    (node.tag == "HostScroll" && ScrollAxis::of(node).scrolls_horizontally())
        || node.children.iter().any(layout_scrolls_horizontally)
}

/// UI79 -- is this `border-<edge>-style`? Kept separate from
/// [`per_edge_border`], which deliberately does not match `-style` so it
/// falls through to the drop reporter.
fn per_edge_border_style(name: &str) -> bool {
    name.strip_prefix("border-")
        .and_then(|rest| rest.rsplit_once('-'))
        .map(|(edge, which)| {
            which == "style" && matches!(edge, "top" | "right" | "bottom" | "left")
        })
        .unwrap_or(false)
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
        .and_then(|prop| {
            prop.value
                .trim()
                .strip_suffix("px")
                .unwrap_or(prop.value.trim())
                .trim()
                .parse::<f64>()
                .ok()
        })
        .is_some_and(|width| width.is_finite() && width > 0.0)
}

/// UI79 -- does any part in this stylesheet author a per-edge border?
///
/// Drives the `drawBehind` / geometry imports. Asked of the STYLE rather
/// than the layout, because this is a style-driven lowering: no tag makes
/// an edge appear, only an authored declaration does.
fn style_has_per_edge_border(style: &StyleDef) -> bool {
    style.parts.iter().any(|part| {
        let authored = part
            .base
            .iter()
            .map(|p| p.name.as_str())
            .chain(
                part.states
                    .iter()
                    .flat_map(|st| st.props.iter().map(|p| p.name.as_str())),
            );
        authored.into_iter().any(|n| {
            per_edge_border(n)
                .map(|(_, which)| which == "width")
                .unwrap_or(false)
        })
    })
}

/// UI79 -- splits `border-<edge>-<width|color>` into an edge index and which
/// half it sets. `None` for anything else, including `-style`, which stays
/// unhandled on purpose so a non-`solid` style is reported rather than drawn
/// solid.
///
/// The index order is CSS's own: top, right, bottom, left.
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

fn is_splittable_container(node: &LayoutNode) -> bool {
    matches!(
        node.tag.as_str(),
        "Box"
            | "Row"
            | "Column"
            | "HostScroll"
            | "HostTable"
            | "HostTableHead"
            | "HostTableBody"
            | "HostTableFoot"
    )
}

fn emit_split_composable_function(
    component_name: &str,
    slots: &[SlotDecl],
    layout_root: &LayoutNode,
    emits: &[EmitDecl],
    part_styles: &PartStyleMap,
    declares_interface: bool,
) -> Result<String, PipelineEmitError> {
    let mut out = String::new();
    let (root_composable, table_context, root_text) =
        root_container_context(layout_root, part_styles);

    let grouped = needs_props_object(slots);
    if grouped && declares_interface {
        emit_props_data_class(&mut out, component_name, slots)?;
    }
    writeln!(out, "@Composable").unwrap();
    writeln!(out, "fun {component_name}(").unwrap();
    if grouped {
        writeln!(out, "    props: {component_name}Props,").unwrap();
        writeln!(out, "    dispatch: ({component_name}Event) -> Unit,").unwrap();
    } else {
        emit_composable_parameters(&mut out, slots, component_name)?;
    }
    writeln!(out, ") {{").unwrap();
    if grouped {
        emit_props_destructuring(&mut out, slots)?;
    }

    let uses_drag = layout_contains_tag(layout_root, "HostDraggable")
        || layout_contains_tag(layout_root, "HostDropTarget");
    let root_depth = if uses_drag { 2 } else { 1 };
    if uses_drag {
        writeln!(
            out,
            "    val `mosaic$dragScope` = remember {{ _MosaicDragScope() }}"
        )
        .unwrap();
        writeln!(
            out,
            "    CompositionLocalProvider(_mosaicDragScopeLocal provides `mosaic$dragScope`) {{"
        )
        .unwrap();
    }
    let root_wheel =
        table_wheel_modifier(layout_root, table_context.as_ref(), component_name);
    let frame = emit_container_frame(
        layout_root,
        root_composable,
        root_depth,
        part_styles,
        &FrameCtx {
            table: table_context.as_ref(),
            text: root_text.as_ref(),
            injected_width: None,
            wheel_modifier: root_wheel.as_deref(),
        },
    );
    out.push_str(&frame.opener);
    let ranges = child_section_ranges(&layout_root.children);
    for (index, _) in ranges.iter().enumerate() {
        write_section_call(&mut out, component_name, index, slots, root_depth + 1)?;
    }
    out.push_str(&frame.closer);
    if uses_drag {
        writeln!(out, "    }}").unwrap();
    }
    writeln!(out, "}}").unwrap();

    let ctx = SectionCtx {
        component_name,
        slots,
        emits,
        part_styles,
        grouped,
    };
    for (index, range) in ranges.into_iter().enumerate() {
        emit_section_fn(
            &mut out,
            &ctx,
            &format!("{component_name}Section{index}"),
            &layout_root.children[range],
            root_composable == "Row",
            table_context.as_ref(),
            frame.child_text.as_ref(),
        )?;
    }

    Ok(out)
}

/// The shared inputs every section function needs, so the recursion below does
/// not thread eight parameters through each level.
struct SectionCtx<'a> {
    component_name: &'a str,
    slots: &'a [SlotDecl],
    emits: &'a [EmitDecl],
    part_styles: &'a PartStyleMap,
    grouped: bool,
}

/// How much generated Kotlin a single section may hold before it is split
/// again.
///
/// The real limit is the JVM's 64KB of **bytecode** per method, which cannot be
/// computed here -- only the Kotlin compiler knows it. Source length is the
/// closest proxy available at emit time, so this is set well below the
/// observed failure point rather than near it: TaskApp's single oversized
/// section was ~113,000 characters when the compiler rejected it, so 40,000
/// leaves roughly a 2.5x margin for a source/bytecode ratio that varies with
/// what the section contains.
///
/// Being wrong in the conservative direction costs an extra private function;
/// being wrong the other way costs an internal compiler error with no pointer
/// to the layout that caused it (#14736).
const MAX_SECTION_SOURCE_CHARS: usize = 40_000;

/// Emit one section function, splitting it into sub-sections when its body is
/// too large for one JVM method.
///
/// Splitting is driven by the size of the **emitted body**, not by the shape of
/// the IR. A child-count or depth heuristic is wrong in both directions: a
/// deep-but-small tree would split needlessly, and a shallow-but-wide one --
/// which is exactly what TaskApp is -- would not split at all.
#[allow(clippy::too_many_arguments)]
fn emit_section_fn(
    out: &mut String,
    ctx: &SectionCtx<'_>,
    name: &str,
    children: &[LayoutNode],
    in_row_scope: bool,
    table_context: Option<&TableContext>,
    child_text: Option<&TextStyleCtx>,
) -> Result<(), PipelineEmitError> {
    let component_name = ctx.component_name;
    let body = emit_children_compose(
        children,
        1,
        component_name,
        ctx.emits,
        ctx.part_styles,
        table_context,
        child_text,
        None,
        None,
        in_row_scope,
    )?;

    // A section can be split further when it is a single container with any
    // children: its children become sub-sections while the container keeps its
    // frame and styles.
    //
    // Deliberately NOT requiring more than one child, unlike the root. A
    // single-child wrapper -- a scroll viewport, a themed Box -- would
    // otherwise be a hard stop with the whole subtree still inside it, which
    // is exactly how TaskApp defeated the first version of this. Descending
    // through it costs one extra function and lets the split reach the wide
    // node underneath.
    let splittable = children.len() == 1
        && is_splittable_container(&children[0])
        && !children[0].children.is_empty()
        && body.len() > MAX_SECTION_SOURCE_CHARS;

    let mut nested = String::new();
    let body = if splittable {
        let node = &children[0];
        let (composable, sub_table, sub_text) = root_container_context(node, ctx.part_styles);
        // Inherit the caller's contexts rather than replacing them.
        //
        // `root_container_context` reports what THIS node establishes, which
        // for a plain Column/Row/Box is nothing at all. Passing its `None`
        // straight through severed the cascade at every split boundary: text
        // that read `Text(err, color = Color(0xFFF1EBE1))` before the split
        // came back as a bare `Text(text = err)`, losing an inherited colour
        // that no longer had a path to it. A node that does establish its own
        // (a HostTable's sheet text) still wins.
        let sub_table = sub_table.as_ref().or(table_context);
        let sub_text = sub_text.as_ref().or(child_text);
        let section_wheel =
            table_wheel_modifier(node, sub_table, component_name);
        let frame = emit_container_frame(
            node,
            composable,
            1,
            ctx.part_styles,
            &FrameCtx {
                table: sub_table,
                text: sub_text,
                injected_width: None,
                wheel_modifier: section_wheel.as_deref(),
            },
        );
        let sub_ranges = child_section_ranges(&node.children);
        let mut inner = String::new();
        inner.push_str(&frame.opener);
        for index in 0..sub_ranges.len() {
            write_named_section_call(&mut inner, &format!("{name}_{index}"), ctx.slots, 2)?;
        }
        inner.push_str(&frame.closer);
        for (index, range) in sub_ranges.into_iter().enumerate() {
            emit_section_fn(
                &mut nested,
                ctx,
                &format!("{name}_{index}"),
                &node.children[range],
                composable == "Row",
                sub_table,
                frame.child_text.as_ref(),
            )?;
        }
        inner
    } else {
        body
    };

    writeln!(out).unwrap();
    writeln!(out, "@OptIn(ExperimentalFoundationApi::class)").unwrap();
    writeln!(out, "@Composable").unwrap();
    let receiver = if in_row_scope { "RowScope." } else { "" };
    writeln!(out, "private fun {receiver}{name}(").unwrap();
    // The sections carry the same arity problem as the root, and worse:
    // there is one per top-level child, so a component that overflows once
    // overflows eight times. Fixing only the root leaves the class
    // unloadable, which is exactly what the first attempt at this did.
    if ctx.grouped {
        writeln!(out, "    props: {component_name}Props,").unwrap();
        writeln!(out, "    dispatch: ({component_name}Event) -> Unit,").unwrap();
    } else {
        emit_composable_parameters(out, ctx.slots, component_name)?;
    }
    writeln!(out, ") {{").unwrap();
    if ctx.grouped {
        emit_props_destructuring(out, ctx.slots)?;
    }
    out.push_str(&body);
    writeln!(out, "}}").unwrap();
    out.push_str(&nested);
    Ok(())
}

fn root_container_context<'a>(
    layout_root: &'a LayoutNode,
    part_styles: &'a PartStyleMap,
) -> (&'static str, Option<TableContext>, Option<TextStyleCtx>) {
    match layout_root.tag.as_str() {
        "HostTable" => {
            let ctx = extract_table_context(layout_root);
            let sheet_text = layout_root
                .part_name
                .as_deref()
                .map(|p| sheet_text_style(part_styles, p))
                .unwrap_or_default();
            ("Column", Some(ctx), Some(sheet_text))
        }
        "HostTableHead" | "HostTableBody" | "HostTableFoot" => ("Column", None, None),
        // The SECOND place a primitive picks its composable -- the first is
        // the `match node.tag` in `emit_node`. UI60 (#14828) had to change
        // both; fixing only one would have left a root `Box` overlaying while
        // every nested one flowed.
        //
        // This arm also had a bug of its own that the same audit found: `Stack`
        // fell through to `_ => Column`, so a root-level `Stack` laid its
        // children out in flow and did not overlay AT ALL -- the exact
        // opposite of the nested-`Stack` behaviour, from the same source tree.
        other => match other {
            // UI29's generic opaque container: children lay out in flow.
            "Box" => ("Column", None, None),
            // UI29's z-axis container: Compose's `Box` layers its children.
            "Stack" => ("Box", None, None),
            "Row" => ("Row", None, None),
            _ => ("Column", None, None),
        },
    }
}

fn child_section_ranges(children: &[LayoutNode]) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let mut i = 0;
    while i < children.len() {
        let end = if children[i].tag == "If" && children.get(i + 1).is_some_and(|n| n.tag == "Else")
        {
            i + 2
        } else {
            i + 1
        };
        ranges.push(i..end);
        i = end;
    }
    ranges
}

// ─────────────────────────────────────────────────────────────────────────────
// The JVM's 255-argument limit
// ─────────────────────────────────────────────────────────────────────────────

/// The JVM's hard cap on argument slots in a method signature.
///
/// This is a class-file format constraint, not a compiler preference: the
/// Kotlin compiler emits the class happily and the **JVM refuses to load it**,
/// so the failure appears at runtime as
/// `ClassFormatError: Too many arguments in method signature`. A component over
/// the limit therefore compiles, packages into an installer, and dies on
/// launch — which is why nothing caught it until Engram's desktop app was
/// actually run.
const JVM_MAX_SIGNATURE_SLOTS: usize = 255;

/// How many argument slots one Kotlin parameter of this type occupies.
///
/// `Long` and `Double` take **two** slots each as JVM primitives; everything
/// else takes one. Nullability matters and is easy to miss: `Double?` is
/// `java.lang.Double`, a reference, so it costs one — the same type costs
/// different amounts depending on whether the slot is optional.
fn kotlin_type_slot_cost(kotlin_type: &str, nullable: bool) -> usize {
    if nullable {
        return 1;
    }
    match kotlin_type {
        "Double" | "Long" => 2,
        _ => 1,
    }
}

/// Total argument slots the emitted composable's signature would occupy.
///
/// Three things beyond the author's slots consume the budget, and they are the
/// reason the practical ceiling sits well below 255:
///
/// - `dispatch`, always present — 1 slot.
/// - `$composer`, added by the Compose compiler plugin — 1 slot.
/// - `$changed` bitmasks, one `Int` per **ten** parameters, also added by the
///   plugin.
///
/// Measured rather than assumed. A probe compiling and *loading* composables of
/// increasing arity put the boundary at exactly 229 String parameters:
///
/// ```text
///   N=229  ->  229 + 2 + ceil(230/10) = 254 slots  ->  loads
///   N=230  ->  230 + 2 + ceil(231/10) = 256 slots  ->  ClassFormatError
/// ```
///
/// Note the probe had to *load* the class: `compileKotlin` succeeds either way,
/// so a compile-only check would have reported both as fine.
pub fn compose_signature_slot_cost(slots: &[SlotDecl]) -> usize {
    let mut cost = 0usize;
    for s in slots {
        let ty = slot_type_to_kotlin(&s.r#type);
        let nullable = !(s.required || s.default.is_some());
        cost += kotlin_type_slot_cost(&ty, nullable);
    }
    // `dispatch`, then the plugin's `$composer` and `$changed` bitmasks. The
    // bitmask count is driven by the PARAMETER count, not the slot cost.
    let parameter_count = slots.len() + 1;
    cost += 1; // dispatch
    cost += 1; // $composer
    cost += parameter_count.div_ceil(10); // $changed
    cost
}

/// Whether this component must take its slots as a single props object.
///
/// Positional parameters are preferred wherever they fit, because Compose skips
/// recomposition **per parameter**: collapsing every slot into one object means
/// any single change recomposes the whole component. Imposing that on every
/// component to accommodate the few that cannot load would be a real regression
/// in output quality, so the shape is chosen by whether the signature fits.
pub fn needs_props_object(slots: &[SlotDecl]) -> bool {
    compose_signature_slot_cost(slots) > JVM_MAX_SIGNATURE_SLOTS
}

/// How many slots go into one props group.
///
/// The props object cannot simply be one data class holding every slot: **a
/// constructor is a method signature too**, and so is the `copy()` a data class
/// generates. A 254-property data class overflows both, which is why the first
/// attempt at this fix moved the failure from `EngramAppKt` to
/// `EngramAppProps` rather than removing it.
///
/// So the slots are chunked into groups, each comfortably inside the limit, and
/// the top-level props class holds the groups. 64 leaves generous headroom even
/// if every slot in a group is a `Double`, which costs two slots each.
pub const PROPS_GROUP_SIZE: usize = 64;

/// Emit the `@Immutable` props classes for a component whose signature will not
/// fit.
///
/// `@Immutable` is load-bearing rather than decorative. Compose skips
/// recomposition by comparing parameters, and it can only do that for a type it
/// knows to be stable; an unannotated class is treated as unstable, so **every**
/// state change would recompose the entire component. That would trade a
/// load-time crash for a performance cliff, which is not a fix.
///
/// Data classes give structural `equals` for free, which is what that
/// comparison uses — another reason not to reach for a mutable builder here.
fn emit_props_data_class(
    out: &mut String,
    component_name: &str,
    slots: &[SlotDecl],
) -> Result<(), PipelineEmitError> {
    let groups: Vec<&[SlotDecl]> = slots.chunks(PROPS_GROUP_SIZE).collect();

    for (index, group) in groups.iter().enumerate() {
        writeln!(
            out,
            "/// Slots {}..{} of [{component_name}].",
            index * PROPS_GROUP_SIZE,
            index * PROPS_GROUP_SIZE + group.len() - 1
        )
        .unwrap();
        writeln!(out, "@Immutable").unwrap();
        writeln!(out, "data class {component_name}Props{index}(").unwrap();
        for s in group.iter() {
            let field = to_camel_case_first_lower(&s.name);
            validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            let ty = slot_type_to_kotlin(&s.r#type);
            let suffix = if s.required || s.default.is_some() {
                ""
            } else {
                "?"
            };
            let default = kotlin_slot_default(s)
                .map(|value| format!(" = {value}"))
                .unwrap_or_default();
            writeln!(out, "    val {field}: {ty}{suffix}{default},").unwrap();
        }
        writeln!(out, ")").unwrap();
        writeln!(out).unwrap();
    }

    writeln!(
        out,
        "/// Slots for [{component_name}], grouped so no signature exceeds the JVM limit."
    )
    .unwrap();
    writeln!(out, "///").unwrap();
    writeln!(
        out,
        "/// This component declares {} slots, whose positional signature would occupy",
        slots.len()
    )
    .unwrap();
    writeln!(
        out,
        "/// {} JVM argument slots -- past the hard limit of {JVM_MAX_SIGNATURE_SLOTS}. The class would",
        compose_signature_slot_cost(slots)
    )
    .unwrap();
    writeln!(
        out,
        "/// compile and package, then fail to load at runtime with ClassFormatError."
    )
    .unwrap();
    writeln!(out, "///").unwrap();
    writeln!(
        out,
        "/// The groups exist because a constructor is a method signature too: one flat"
    )
    .unwrap();
    writeln!(
        out,
        "/// data class of {} properties would overflow its own constructor and copy().",
        slots.len()
    )
    .unwrap();
    writeln!(out, "@Immutable").unwrap();
    writeln!(out, "data class {component_name}Props(").unwrap();
    for index in 0..groups.len() {
        writeln!(out, "    val group{index}: {component_name}Props{index},").unwrap();
    }
    writeln!(out, ")").unwrap();
    writeln!(out).unwrap();
    Ok(())
}

/// Bind every props field to a local `val`, so the generated body can keep
/// referring to slots by their bare names.
///
/// Locals are not argument slots, so this costs nothing against the limit, and
/// it keeps the props-object shape a change to the *signature* only. The
/// alternative -- rewriting every reference in the body to `props.field` --
/// would mean two code paths through all of the body emission, which is far
/// more surface for the two shapes to drift apart.
fn emit_props_destructuring(
    out: &mut String,
    slots: &[SlotDecl],
) -> Result<(), PipelineEmitError> {
    for (position, s) in slots.iter().enumerate() {
        let field = to_camel_case_first_lower(&s.name);
        validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
        let group = position / PROPS_GROUP_SIZE;
        writeln!(out, "    val {field} = props.group{group}.{field}").unwrap();
    }
    Ok(())
}

fn emit_composable_parameters(
    out: &mut String,
    slots: &[SlotDecl],
    component_name: &str,
) -> Result<(), PipelineEmitError> {
    emit_composable_parameters_only(out, slots)?;
    writeln!(out, "    dispatch: ({component_name}Event) -> Unit,").unwrap();
    Ok(())
}

/// The slot parameters alone, without `dispatch`.
fn emit_composable_parameters_only(
    out: &mut String,
    slots: &[SlotDecl],
) -> Result<(), PipelineEmitError> {
    for s in slots {
        let field = to_camel_case_first_lower(&s.name);
        validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
        let ty = slot_type_to_kotlin(&s.r#type);
        let suffix = if s.required || s.default.is_some() {
            ""
        } else {
            "?"
        };
        let default = kotlin_slot_default(s)
            .map(|value| format!(" = {value}"))
            .unwrap_or_default();
        writeln!(out, "    {field}: {ty}{suffix}{default},").unwrap();
    }
    Ok(())
}

fn write_section_call(
    out: &mut String,
    component_name: &str,
    index: usize,
    slots: &[SlotDecl],
    depth: usize,
) -> Result<(), PipelineEmitError> {
    write_named_section_call(out, &format!("{component_name}Section{index}"), slots, depth)
}

/// Call a section function by name.
///
/// Split out from [`write_section_call`] so nested sections, whose names carry
/// their parent's (`…Section1_0`), reuse the same argument-forwarding rather
/// than growing a second copy of it that could drift.
fn write_named_section_call(
    out: &mut String,
    name: &str,
    slots: &[SlotDecl],
    depth: usize,
) -> Result<(), PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    writeln!(out, "{pad}{name}(").unwrap();
    if needs_props_object(slots) {
        // The caller destructured `props` into locals, so rebuild it rather
        // than passing 254 locals back in -- which would reintroduce the very
        // signature this exists to avoid.
        writeln!(out, "{inner}props,").unwrap();
    } else {
        for s in slots {
            let field = to_camel_case_first_lower(&s.name);
            validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            writeln!(out, "{inner}{field},").unwrap();
        }
    }
    writeln!(out, "{inner}dispatch,").unwrap();
    writeln!(out, "{pad})").unwrap();
    Ok(())
}

// =====================================================================
// Part-style lowering — `.msl` `part` blocks → Compose `Modifier`.
//
// Covers BASE styles AND state-block lowering (`state selected {...}`,
// `state editing {...}`). Slot-owned enum states are activated from
// composable parameters; layout `state-when-<name>: ( expr )` props
// (UI28-1 / Task #35) activate the existing structural/interaction path.
// Each state's overriding properties fold into the Modifier chain as
// nested `if (cond) ... else ...` expressions.
// =====================================================================

/// Style props and ordered slot-owned state metadata, built once in
/// [`from_pipeline`] and threaded through the walker. Base entries are keyed
/// by part name; state blocks retain composite `{part}:{state}` keys for the
/// structural/interaction path. Slot-owned states are grouped by part in
/// `.mil` slot declaration order.
struct SlotStateStyle {
    cond_expr: String,
    props: Vec<StyleProp>,
}

struct PartStyleMap {
    props: HashMap<String, Vec<StyleProp>>,
    slot_states: HashMap<String, Vec<SlotStateStyle>>,
    /// UI59 -- parts the `flex-shrink: 0` width guard applies to.
    ///
    /// Precomputed once from the layout and carried HERE, on the map that
    /// is already threaded through every writer, so the emitter and the
    /// drop reporter read the SAME set rather than each deciding for
    /// itself. Two separate notions drifted in both directions on the real
    /// product: two parts were un-reported that never got a guard (a
    /// silent drop) and three were reported that did.
    width_guarded: HashSet<String>,
    /// Leaf controls whose `width: 100%` lowers to `fillMaxWidth()`; see
    /// [`parts_filling_width`]. Precomputed for the same reason as
    /// `width_guarded`: leaf writers have no `in_row_scope` of their own.
    fill_width: HashSet<String>,
    /// Leaf parts that take a RowScope `weight` from a percentage width;
    /// see [`leaf_parts_row_weighted`]. Part name → weight.
    row_weighted_leaf: HashMap<String, String>,
    /// `Text` parts' own `text-align` as a `TextAlign`, and those that also
    /// fill their parent's width; see [`text_parts_aligned`].
    text_align: HashMap<String, &'static str>,
    text_align_fill: HashSet<String>,
    /// Wrapping Rows lowered to `_MosaicWrapRow`, and their items' fractions;
    /// see [`wrap_rows_and_items`].
    wrap_rows: HashSet<String>,
    wrap_items: HashMap<String, String>,
}

impl PartStyleMap {
    fn get(&self, key: &str) -> Option<&Vec<StyleProp>> {
        self.props.get(key)
    }


    /// UI59 §4 -- does this part get the no-shrink width floor?
    ///
    /// Read by LEAF writers, which have no `in_row_scope` of their own.
    /// Containers ask the walk directly; both answers come from
    /// [`parts_width_guarded`], so the two cannot drift.
    fn is_width_guarded(&self, part: &str) -> bool {
        self.width_guarded.contains(part)
    }

    /// Populate [`Self::width_guarded`] once the layout is known.
    fn resolve_width_guards(&mut self, root: &LayoutNode) {
        self.width_guarded = parts_width_guarded(root, self);
        self.fill_width = parts_filling_width(root, self);
        self.row_weighted_leaf = leaf_parts_row_weighted(root, self);
        (self.text_align, self.text_align_fill) = text_parts_aligned(root, self);
        (self.wrap_rows, self.wrap_items) = wrap_rows_and_items(root, self);
    }

    /// Does this wrapping Row lower to `_MosaicWrapRow`?
    fn is_wrap_row(&self, part: &str) -> bool {
        self.wrap_rows.contains(part)
    }

    /// The fraction a `_MosaicWrapRow` item takes, if this part is one.
    fn wrap_item_fraction(&self, part: &str) -> Option<&str> {
        self.wrap_items.get(part).map(String::as_str)
    }

    /// The `TextAlign` a `Text` part takes, if it authors `text-align`.
    fn text_align(&self, part: &str) -> Option<&'static str> {
        self.text_align.get(part).copied()
    }

    /// Does this `Text` part fill its parent so its `text-align` can act?
    fn text_align_fills(&self, part: &str) -> bool {
        self.text_align_fill.contains(part)
    }

    /// Does any `Text` use `TextAlign` (so the file needs its import)?
    fn uses_text_align(&self) -> bool {
        !self.text_align.is_empty()
    }

    /// The RowScope weight a leaf part takes, if any.
    fn leaf_row_weight(&self, part: &str) -> Option<&str> {
        self.row_weighted_leaf.get(part).map(String::as_str)
    }

    /// Does this leaf control's `width: 100%` lower to `fillMaxWidth()`?
    fn fills_width(&self, part: &str) -> bool {
        self.fill_width.contains(part)
    }
}

/// Build the part-style indexes from a [`StyleDef`]. Props remain
/// `Vec<StyleProp>` rather than pre-rendered strings so each node can lower
/// them with the correct indentation and active condition layers.
fn build_part_style_map(style: &StyleDef, slots: &[SlotDecl]) -> PartStyleMap {
    let mut props = HashMap::with_capacity(style.parts.len());
    let mut slot_states = HashMap::new();
    for part in &style.parts {
        if !part.base.is_empty() {
            props.insert(part.name.clone(), part.base.clone());
        }
        // State blocks surface under a composite `{part}:{state}` key so
        // [`collect_state_layers`] can look up the matching state-when
        // prop without re-walking `style.parts`.
        for state in &part.states {
            if !state.props.is_empty() {
                let key = format!("{}:{}", part.name, state.state);
                props.insert(key, state.props.clone());
            }
        }

        // UI49 — model-owned enum states become ordinary conditional
        // style layers. Walk the slots first so simultaneous axes retain
        // their .mil declaration order; collect_state_layers appends the
        // existing state-when layers afterward so interaction/structural
        // predicates remain more specific.
        let mut owned = Vec::new();
        for slot in slots {
            let slot_ident = to_camel_case_first_lower(&slot.name);
            for state in part
                .states
                .iter()
                .filter(|state| state.slot.as_deref() == Some(slot.name.as_str()))
            {
                if state.props.is_empty() {
                    continue;
                }
                // UI57 -- a bool slot activates by truthiness, using the
                // same helper the rest of the generated composable uses.
                let cond_expr = if state.slot_is_bool {
                    format!("(_mosaicTruthy({slot_ident}))")
                } else {
                    format!(
                        "({slot_ident} == \"{}\")",
                        escape_kotlin_string(&state.state)
                    )
                };
                owned.push(SlotStateStyle {
                    cond_expr,
                    props: state.props.clone(),
                });
            }
        }
        if !owned.is_empty() {
            slot_states.insert(part.name.clone(), owned);
        }
    }
    PartStyleMap {
        props,
        slot_states,
        width_guarded: HashSet::new(),
        fill_width: HashSet::new(),
        row_weighted_leaf: HashMap::new(),
        text_align: HashMap::new(),
        text_align_fill: HashSet::new(),
        wrap_rows: HashSet::new(),
        wrap_items: HashMap::new(),
    }
}

// =====================================================================
// HostTable column-widths threading — TableContext
// =====================================================================

/// Per-`HostTable` discovered context for column-width threading.
///
/// Compose has no direct analog of HTML's `<colgroup><col width>` — the
/// kernel's `HostTableColGroup` block carries per-column widths via a
/// slot which the .mll's
/// `For ( each: slot: column-widths, as: w, index: cw ) { Col [col] ( width: ( w ) ) }`
/// shape lifts to a list.  To render those widths in Compose we attach
/// `.width(columnWidths[_kotlinIdx<idx>].dp)` to each cell `Box`, where
/// `_kotlinIdx<idx>` is the `Int` shadow of the column index from the
/// enclosing cell-emitting `For` (the `index:` binding is re-bound to a
/// `Double` named `<idx>`, which cannot index a Kotlin `List`; the
/// `_kotlinIdx<idx>` `Int` shadow can).
///
/// `column_widths_slot` is `None` when the HostTable has no
/// `HostTableColGroup`, when the ColGroup does not contain a `For` whose
/// body is a `Col`, or when the For's `each:` is not a `SlotRef`.  In
/// any of those cases the emitter falls back to auto-sized cells.
#[derive(Clone)]
struct TableContext {
    /// Kotlin identifier (e.g. `columnWidths`) referring to the
    /// column-widths `List<Double>`.  `None` when no addressable
    /// column-widths slot was discovered; cells render unchanged.
    column_widths_slot: Option<String>,
    native_semantics: Option<NativeTableSemantics>,
    semantic_scope: TableSemanticScope,
}

#[derive(Clone)]
struct NativeTableSemantics {
    row_count: String,
    column_count: String,
    /// Whether column 0 is the fixed leading cell, so every `For`-produced
    /// cell sits one column further right than its loop index (#14843).
    leading_cell: bool,
}

#[derive(Clone, Default)]
enum TableSemanticScope {
    #[default]
    Root,
    HeaderSection,
    BodySection,
    HeaderCell {
        column_index: String,
    },
    BodyRow {
        row_index: String,
    },
    BodyCell {
        row_index: String,
        column_index: String,
    },
    /// The fixed cell that opens a row, before the `For` -- the corner in the
    /// header and the row-header in each body row (#14843).
    ///
    /// It needs its own variant because `in_loop` is what advances the scope
    /// to a cell, and this cell is not in a loop. Without it the two authored
    /// roles that live here, `corner` and `row-header`, got no semantics at
    /// all while `column-header` and `data` got theirs.
    LeadingCell {
        row_index: Option<String>,
    },
}

struct ComposeSemanticTableShape<'a> {
    header_cells: &'a LayoutNode,
    body_rows: &'a LayoutNode,
    /// Whether each row opens with a fixed cell before the `For` -- the
    /// corner cell in the header and the row-header cell in each body row
    /// (#14843).
    ///
    /// `RowHeaderGrid` has this shape and `Grid` does not, and until now the
    /// predicate required EXACTLY one child per row, so VisiCalc's table was
    /// not recognised at all: no `collectionInfo`, no `collectionItemInfo`,
    /// and `accessibility.table-semantics-missing` on the only HostTable in
    /// the product.
    leading_cell: bool,
}

fn compose_semantic_table_shape(host_table: &LayoutNode) -> Option<ComposeSemanticTableShape<'_>> {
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
    // One child is `Grid`; two is `RowHeaderGrid`, whose row opens with a
    // fixed corner cell before the `For` (#14843).
    let (header_leading, header_cells) = match header_row.children.as_slice() {
        [cells] => (false, cells),
        [leading, cells] if leading.tag == "Box" => (true, cells),
        _ => return None,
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
    let (body_leading, body_cells) = match body_row.children.as_slice() {
        [cells] => (false, cells),
        [leading, cells] if leading.tag == "Box" => (true, cells),
        _ => return None,
    };
    // Both rows must agree. A header with a corner cell and body rows without
    // one (or the reverse) is a ragged table whose column indices would be off
    // by one for half the cells -- worse than reporting no semantics at all.
    if header_leading != body_leading {
        return None;
    }
    let [body_cell] = body_cells.children.as_slice() else {
        return None;
    };

    if header_row.tag != "Row"
        || header_cells.tag != "For"
        || body_rows.tag != "For"
        || body_row.tag != "Row"
        || body_cells.tag != "For"
        || header_cell.tag != "Box"
        || body_cell.tag != "Box"
        || find_keyword_prop(header_cells, "index").is_none()
        || find_keyword_prop(body_rows, "index").is_none()
        || find_keyword_prop(body_cells, "index").is_none()
        || for_collection_expr(header_cells).is_none()
        || for_collection_expr(body_rows).is_none()
    {
        return None;
    }

    Some(ComposeSemanticTableShape {
        header_cells,
        body_rows,
        leading_cell: header_leading,
    })
}

/// Returns whether a HostTable has the canonical dynamic Grid structure that
/// Compose lowers with native collection, header, row, and cell coordinates.
/// Package capability analysis calls this same predicate so strict-profile
/// reporting cannot drift away from the emitted semantics.
pub fn host_table_has_native_semantics(host_table: &LayoutNode) -> bool {
    compose_semantic_table_shape(host_table).is_some()
}

fn layout_has_native_table_semantics(node: &LayoutNode) -> bool {
    (node.tag == "HostTable" && host_table_has_native_semantics(node))
        || node.children.iter().any(layout_has_native_table_semantics)
}

fn layout_has_text_role(node: &LayoutNode, role: &str) -> bool {
    (node.tag == "Text"
        && matches!(find_prop_value(node, "a11y-role"), Some(LayoutPropValue::Keyword(value)) if value == role))
        || node
            .children
            .iter()
            .any(|child| layout_has_text_role(child, role))
}

fn layout_has_text_replacement_semantics(node: &LayoutNode) -> bool {
    (node.tag == "Text"
        && (matches!(
            find_prop_value(node, "a11y-label"),
            Some(LayoutPropValue::String(_) | LayoutPropValue::SlotRef(_))
        ) || layout_node_is_accessibility_hidden(node)))
        || node
            .children
            .iter()
            .any(layout_has_text_replacement_semantics)
}

fn layout_node_is_accessibility_hidden(node: &LayoutNode) -> bool {
    matches!(find_prop_value(node, "a11y-role"), Some(LayoutPropValue::Keyword(value)) if value == "none")
        || matches!(find_prop_value(node, "a11y-hidden"), Some(LayoutPropValue::Keyword(value)) if value == "true")
}

fn for_collection_expr(node: &LayoutNode) -> Option<String> {
    match find_prop_value(node, "each")? {
        LayoutPropValue::SlotRef(slot) | LayoutPropValue::Keyword(slot) => {
            Some(to_camel_case_first_lower(slot))
        }
        LayoutPropValue::Expr(expression) => Some(format!("({})", expression.trim())),
        LayoutPropValue::String(_) | LayoutPropValue::Number(_) | LayoutPropValue::EmitRef(_) => {
            None
        }
    }
}

/// Scan a `HostTable` node's immediate children for a
/// `HostTableColGroup > For (each: slot: <name>) { Col ... }` shape and
/// extract the column-widths slot name (camel-cased).  Mirrors the
/// SwiftUI emitter's `extract_table_context`.
fn extract_table_context(host_table: &LayoutNode) -> TableContext {
    let native_semantics = compose_semantic_table_shape(host_table).and_then(|shape| {
        let headers = for_collection_expr(shape.header_cells)?;
        Some(NativeTableSemantics {
            row_count: format!("{}.size + 1", for_collection_expr(shape.body_rows)?),
            // The fixed leading cell is a real column and has to be counted,
            // or a screen reader is told the sheet has one fewer column than
            // it has cells in each row (#14843).
            column_count: if shape.leading_cell {
                format!("{headers}.size + 1")
            } else {
                format!("{headers}.size")
            },
            leading_cell: shape.leading_cell,
        })
    });
    for child in &host_table.children {
        if child.tag != "HostTableColGroup" {
            continue;
        }
        for cg_child in &child.children {
            if cg_child.tag != "For" {
                continue;
            }
            let has_col = cg_child.children.iter().any(|n| n.tag == "Col");
            if !has_col {
                continue;
            }
            if let Some(slot) = find_slot_ref_prop(cg_child, "each") {
                let camel = to_camel_case_first_lower(slot);
                if validate_safe_identifier(&camel).is_ok() {
                    return TableContext {
                        column_widths_slot: Some(camel),
                        native_semantics,
                        semantic_scope: TableSemanticScope::Root,
                    };
                }
            }
        }
    }
    TableContext {
        column_widths_slot: None,
        native_semantics,
        semantic_scope: TableSemanticScope::Root,
    }
}

impl TableContext {
    fn in_section(&self, tag: &str) -> Self {
        let mut next = self.clone();
        if self.native_semantics.is_some() {
            next.semantic_scope = match tag {
                "HostTableHead" => TableSemanticScope::HeaderSection,
                "HostTableBody" => TableSemanticScope::BodySection,
                _ => self.semantic_scope.clone(),
            };
        }
        next
    }

    fn in_loop(&self, index: Option<&str>) -> Self {
        let mut next = self.clone();
        let Some(index) = index else {
            return next;
        };
        let kotlin_index = format!("_kotlinIdx{index}");
        next.semantic_scope = match &self.semantic_scope {
            TableSemanticScope::HeaderSection => TableSemanticScope::HeaderCell {
                column_index: kotlin_index,
            },
            TableSemanticScope::BodySection => TableSemanticScope::BodyRow {
                row_index: kotlin_index,
            },
            TableSemanticScope::BodyRow { row_index } => TableSemanticScope::BodyCell {
                row_index: row_index.clone(),
                column_index: kotlin_index,
            },
            other => other.clone(),
        };
        next
    }
}

/// A `For`-produced cell's column index, shifted past the fixed leading cell
/// when the table has one (#14843).
///
/// The loop index counts data columns from zero; with a corner/row-header
/// column present, data column 0 is the table's column 1.
fn column_offset(semantics: &NativeTableSemantics, column_index: &str) -> String {
    if semantics.leading_cell {
        format!("{column_index} + 1")
    } else {
        column_index.to_string()
    }
}

/// `Modifier.focusable()` for a `HostTable` that authors `focusable: true`
/// (#14843).
///
/// A separate modifier rather than part of the semantics block: `focusable`
/// is a focus-system participation flag, not an accessibility property, and
/// Compose spells the two differently. The emitter already uses this exact
/// call for `HostDraggable`.
///
/// Only `true` counts. `focusable: false` is the default and emitting
/// `focusable(enabled = false)` would add a modifier that changes nothing.
fn table_focus_modifier(node: &LayoutNode, table_ctx: Option<&TableContext>) -> Option<String> {
    let ctx = table_ctx?;
    if !matches!(ctx.semantic_scope, TableSemanticScope::Root) || node.tag != "HostTable" {
        return None;
    }
    matches!(
        find_prop_value(node, "focusable"),
        Some(LayoutPropValue::Keyword(v)) if v == "true"
    )
    .then(|| "focusable()".to_string())
}

/// The state holder the wheel accumulator needs, emitted just before the
/// table's composable (UI73).
///
/// A `Modifier` cannot hold state, and the fractional remainder has to
/// survive between scroll events, so this is a line rather than another
/// chain segment.
fn table_wheel_state_prelude(
    node: &LayoutNode,
    table_ctx: Option<&TableContext>,
) -> Option<String> {
    table_wheel_shift_event(node, table_ctx)
        .map(|_| "val mosaicWheelRows = remember { mutableStateOf(0f) }".to_string())
}

/// The `onViewportShift` event this table routes its wheel to, if it is
/// wired for virtual scrolling at all (UI73).
///
/// All three of `onViewportShift`, `viewport-offset` and `total-rows` are
/// required: the delta is meaningless without the offset to clamp against
/// and the total to clamp to. A table missing any of them is not wired for
/// virtual scrolling and gets no handler.
fn table_wheel_shift_event(
    node: &LayoutNode,
    table_ctx: Option<&TableContext>,
) -> Option<(String, String, String, String)> {
    let ctx = table_ctx?;
    if !matches!(ctx.semantic_scope, TableSemanticScope::Root) || node.tag != "HostTable" {
        return None;
    }
    let event = find_emit_ref_prop(node, "onViewportShift")?;
    let offset = find_slot_ref_prop(node, "viewport-offset")?;
    let total = find_slot_ref_prop(node, "total-rows")?;
    // The rendered row count, from the same collection the semantics row
    // count is derived from -- so the clamp and the announced row count
    // cannot disagree.
    let rendered = for_collection_expr(compose_semantic_table_shape(node)?.body_rows)?;
    Some((
        event.to_string(),
        to_camel_case_first_lower(offset),
        to_camel_case_first_lower(total),
        rendered,
    ))
}

/// Route the table's scroll wheel to `onViewportShift` (UI73).
///
/// Mirrors `mosaic-emit-react/src/table_capacity.ts`: ignore the event when
/// the horizontal delta dominates, clamp at both ends of the virtual window
/// and reset the accumulator when clamped, and carry the fractional
/// remainder between events, discarding it on a direction change.
///
/// ONE DELIBERATE DIFFERENCE. React divides `deltaY` by a measured row pitch
/// because the DOM reports pixels. Compose's `scrollDelta.y` is already in
/// LINE units -- a wheel notch is 1.0 -- so there is no pitch, no
/// measurement pass, and no analogue of React's `deltaMode` branch. The
/// accumulator still earns its place: a trackpad delivers fractional lines.
///
/// The `.toInt()` / `.toDouble()` crossings are not decoration: a mosstyle
/// `number` slot lowers to a Kotlin `Double`, so the clamp arithmetic and the
/// dispatched payload each need one. COMPILING the generated project is what
/// surfaced that -- the shape type-checked against an `Int` fixture when the
/// API was verified, and only the real project has the real slot types.
fn table_wheel_modifier(
    node: &LayoutNode,
    table_ctx: Option<&TableContext>,
    component_name: &str,
) -> Option<String> {
    let (event, offset, total, rendered) = table_wheel_shift_event(node, table_ctx)?;
    let case = pascalize(&strip_on_prefix(&event));
    Some(format!(
        "onPointerEvent(PointerEventType.Scroll) {{ event ->          val mosaicDelta = event.changes.first().scrollDelta;          if (abs(mosaicDelta.x) < abs(mosaicDelta.y) && mosaicDelta.y != 0f) {{          val mosaicLimit = maxOf(0, {total}.toInt() - {rendered}.size);          if ((mosaicDelta.y < 0f && {offset}.toInt() <= 0) || (mosaicDelta.y > 0f && {offset}.toInt() >= mosaicLimit)) {{          mosaicWheelRows.value = 0f          }} else {{          val mosaicCarried = if (sign(mosaicWheelRows.value) == sign(mosaicDelta.y)) mosaicWheelRows.value else 0f;          val mosaicAccumulated = mosaicCarried + mosaicDelta.y;          val mosaicRows = mosaicAccumulated.toInt();          mosaicWheelRows.value = mosaicAccumulated - mosaicRows;          if (mosaicRows != 0) dispatch({component_name}Event.{case}(rows = mosaicRows.toDouble()))          }} }} }}"
    ))
}

/// Whether any table in this layout routes its wheel, and so whether the
/// file needs the pointer imports and the opt-in (UI73).
fn layout_has_table_wheel_routing(node: &LayoutNode) -> bool {
    (node.tag == "HostTable" && host_table_has_wheel_routing(node))
        || node.children.iter().any(layout_has_table_wheel_routing)
}

/// Whether Compose routes this table's wheel to `onViewportShift` (UI73).
///
/// The capability analysis asks this so the degradation report cannot drift
/// from what the emitter emits.
pub fn host_table_has_wheel_routing(host_table: &LayoutNode) -> bool {
    // The scope check inside wants a root TableContext; build the one the
    // emitter would.
    let ctx = extract_table_context(host_table);
    table_wheel_shift_event(host_table, Some(&ctx)).is_some()
}

/// Whether Compose lowers a `HostTable`'s authored focus and accessible name
/// (#14843).
///
/// Package capability analysis calls this so the strict-profile report cannot
/// drift from what is actually emitted -- the same arrangement
/// `host_table_has_native_semantics` uses. Before this, the degradation was
/// gated on `backend != React` with no per-backend question at all, so it
/// said nothing about what Compose could express.
pub fn host_table_has_focus_semantics(host_table: &LayoutNode) -> bool {
    // The label rides in the collection-semantics block, so it is only
    // emitted when that block is. `focusable` stands alone and always is.
    compose_semantic_table_shape(host_table).is_some()
}

fn table_semantics_modifier(node: &LayoutNode, table_ctx: Option<&TableContext>) -> Option<String> {
    let ctx = table_ctx?;
    let semantics = ctx.native_semantics.as_ref()?;
    match (&ctx.semantic_scope, node.tag.as_str()) {
        (TableSemanticScope::Root, "HostTable") => {
            // An authored `a11y-label` joins the same semantics block rather
            // than getting its own modifier: two `semantics { }` blocks on one
            // node do not merge, the later silently replaces the earlier, and
            // the collection info is the half that would be lost (#14843).
            let label = match find_prop_value(node, "a11y-label") {
                Some(LayoutPropValue::String(text)) => {
                    Some(format!("; contentDescription = \"{}\"", escape_kotlin_string(text)))
                }
                Some(LayoutPropValue::SlotRef(slot)) => Some(format!(
                    "; contentDescription = {}",
                    to_camel_case_first_lower(slot)
                )),
                _ => None,
            }
            .unwrap_or_default();
            Some(format!(
                "semantics {{ collectionInfo = CollectionInfo(rowCount = {}, columnCount = {}){label} }}",
                semantics.row_count, semantics.column_count
            ))
        }
        (TableSemanticScope::HeaderCell { column_index }, "Box") => {
            let column = column_offset(semantics, column_index);
            Some(format!(
                "semantics {{ collectionItemInfo = CollectionItemInfo(rowIndex = 0, rowSpan = 1, columnIndex = {column}, columnSpan = 1); heading() }}"
            ))
        }
        // The fixed leading cell. In a header row it is the corner; in a
        // body row it labels its row, so it gets `heading()` -- the
        // nearest thing Compose has to React's `scope="row"`.
        (TableSemanticScope::LeadingCell { row_index }, "Box") => Some(match row_index {
            Some(row) => format!(
                "semantics {{ collectionItemInfo = CollectionItemInfo(rowIndex = {row} + 1, rowSpan = 1, columnIndex = 0, columnSpan = 1); heading() }}"
            ),
            None => "semantics { collectionItemInfo = CollectionItemInfo(rowIndex = 0, rowSpan = 1, columnIndex = 0, columnSpan = 1) }"
                .to_string(),
        }),
        (
            TableSemanticScope::BodyCell {
                row_index,
                column_index,
            },
            "Box",
        ) => {
            let column = column_offset(semantics, column_index);
            Some(format!(
                "semantics {{ collectionItemInfo = CollectionItemInfo(rowIndex = {row_index} + 1, rowSpan = 1, columnIndex = {column}, columnSpan = 1) }}"
            ))
        }
        _ => None,
    }
}

/// One state layer collected from a node's `state-when-<X>: ( expr )`
/// props.  `cond_expr` is the Kotlin predicate text; `props` is the
/// matching `state X { ... }` block's overriding props.  Order is
/// declaration order on the node — the LAST layer becomes the
/// OUTERMOST `if` condition (highest precedence), matching React +
/// SwiftUI.
struct StateLayer<'a> {
    /// The Kotlin conditional expression text, e.g.
    /// `( r == editRow && c == editCol )`.
    cond_expr: String,
    /// The state block's overriding properties.
    props: &'a [StyleProp],
}

/// Walk a layout node's props for `state-when-<X>: ( expr )` entries and
/// produce a list of [`StateLayer`] values the Modifier-chain builder
/// can fold into nested `if/else` expressions.  Mirrors the SwiftUI
/// emitter's `collect_state_layers`.
///
/// **Trust model.** The `cond_expr` text comes from the developer-
/// supplied `.msl` / `.mll` source and is interpolated verbatim into
/// the generated Kotlin inside a parenthesised position.  The moslayout
/// parser already wraps `Expr` values in `( ... )`, so balanced parens
/// keep the expression contained — the same posture React + SwiftUI
/// take.
fn collect_state_layers<'a>(
    node: &LayoutNode,
    part_name: &str,
    part_styles: &'a PartStyleMap,
) -> Vec<StateLayer<'a>> {
    let mut layers = Vec::new();
    if let Some(owned) = part_styles.slot_states.get(part_name) {
        layers.extend(owned.iter().map(|state| StateLayer {
            cond_expr: state.cond_expr.clone(),
            props: state.props.as_slice(),
        }));
    }
    for prop in &node.props {
        let Some(state_name) = prop.name.strip_prefix("state-when-") else {
            continue;
        };
        let state_key = format!("{part_name}:{state_name}");
        let Some(state_props) = part_styles.get(&state_key) else {
            // `state-when-X` declared without a matching `state X { }`
            // block — silently skip (matches React/SwiftUI posture).
            continue;
        };
        if state_props.is_empty() {
            continue;
        }
        let cond_expr = match &prop.value {
            LayoutPropValue::Expr(t) => format!("(_mosaicTruthy({t}))"),
            LayoutPropValue::SlotRef(s) => {
                format!("(_mosaicTruthy({}))", to_camel_case_first_lower(s))
            }
            LayoutPropValue::Keyword(k) if k == "true" || k == "false" => {
                format!("({k})")
            }
            LayoutPropValue::Keyword(k) => format!("(_mosaicTruthy({k}))"),
            // EmitRef / Number / String don't make sense as boolean
            // predicates — drop the whole layer.
            _ => continue,
        };
        layers.push(StateLayer {
            cond_expr,
            props: state_props.as_slice(),
        });
    }
    layers
}

/// Strip a trailing `px` suffix from a CSS length value.
/// `strip_css_px("12px")` → `"12"`; `strip_css_px("auto")` → `"auto"`.
fn strip_css_px(v: &str) -> &str {
    v.strip_suffix("px").unwrap_or(v)
}

/// A CSS length reduced to the bare number Compose needs, or `None` when
/// the value is not one.
///
/// SECURITY -- this is the ONLY thing standing between an authored length
/// and an unquoted position in generated Kotlin. `strip_css_px` merely
/// removes a trailing `px`; it validates nothing. The emitted forms are
/// bare interpolations (`fontSize = {sz}.sp`, `width = {w}.dp`), so an
/// unvalidated value lands inside a Kotlin argument list, and `.msl`
/// admits a quoted STRING that reaches here verbatim. A `sheet` part with
/// `font-size: "0.sp, color = Color.Red); mosaicPwn("` would otherwise
/// emit exactly that as code.
///
/// Hoisted to module scope (#15141) so there is ONE definition: it used
/// to be nested inside `compose_box_style`, which left `sheet_text_style`
/// -- the one other place that lowers `font-size` -- reaching the same
/// unquoted sink through `strip_css_px` alone, unguarded.
fn px_or_none(v: &str) -> Option<String> {
    let stripped = strip_css_px(v);
    if !stripped.is_empty()
        && stripped
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == '-')
    {
        Some(stripped.to_string())
    } else {
        None
    }
}


/// Convert a CSS color value to a Jetpack Compose `Color(...)`
/// expression.
///
/// | input            | output                                |
/// |------------------|---------------------------------------|
/// | `#rrggbb`        | `Color(0xFFrrggbb)` (opaque)          |
/// | `#rgb`           | nibble-expanded then `Color(0xFF..)`  |
/// | `white`/`black`  | `Color.White` / `Color.Black`         |
/// | `transparent`    | `Color.Transparent`                   |
/// | anything else    | `Color.Transparent` (safe fallback)   |
///
/// Compose's `Color(0xAARRGGBB)` packs alpha in the high byte; CSS hex
/// colors are opaque, so we force `FF` alpha.  Letters are upper-cased
/// so the emitted literal is stable for the unit tests.
/// A Compose `Color` expression for an authored colour, or `None` when the
/// value is not one this emitter can resolve.
///
/// #15141 -- this used to be total, with `_ => Color.Transparent`. A
/// catch-all transparent is the worst possible answer: it compiles, it
/// renders, and what it renders is INVISIBLE, so the failure surfaces as
/// "the text disappeared" long after the authored value that caused it.
/// Two ways in, both real:
///
///  - `color: inherit`, a CSS-wide keyword and a perfectly reasonable
///    thing to author, produced `TextStyle(color = Color.Transparent)`.
///    Caught by reading emitted Kotlin while fixing #15048.
///  - Any colour name Compose has no case for -- `rebeccapurple`, a typo,
///    a design-token name -- did the same thing silently.
///
/// Returning `None` lets each caller keep whatever it already had, which
/// for text means the inherited style: unstyled rather than invisible.
/// That matches how `px_or_none` already behaves for lengths in this file.
fn compose_color_value(v: &str) -> Option<String> {
    let trimmed = v.trim();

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
        return Some(format!("Color(0xFF{})", hex.to_uppercase()));
    }

    match trimmed {
        "white" => Some("Color.White".to_string()),
        "black" => Some("Color.Black".to_string()),
        // `transparent` stays a REAL answer -- an author asking for
        // nothing painted gets nothing painted. Only the catch-all goes.
        "transparent" | "clear" => Some("Color.Transparent".to_string()),
        "red" => Some("Color.Red".to_string()),
        "green" => Some("Color.Green".to_string()),
        "blue" => Some("Color.Blue".to_string()),
        "gray" | "grey" => Some("Color.Gray".to_string()),
        _ => None,
    }
}

// =====================================================================
// UI39 — `Path`, a kernel drawing primitive (#12028 item 3)
// =====================================================================

/// `Path`'s resolved `.msl` paint props — `background`/`border-color`/
/// `border-width` (UI39 §3.2's zero-new-style-properties design: `Path`
/// reuses these three rather than inventing a fill/stroke vocabulary).
/// `fill`/`stroke` are `None` when the author didn't set the
/// corresponding prop, rather than defaulting to a colour — mirrors the
/// XAML/Qt/Flutter lowerings, where an unset fill/stroke renders
/// nothing rather than a surprise colour.
struct PathPaint {
    fill: Option<String>,
    stroke: Option<String>,
    stroke_width: String,
}

fn path_paint(node: &LayoutNode, part_styles: &PartStyleMap) -> PathPaint {
    let props: &[StyleProp] = node
        .part_name
        .as_deref()
        .and_then(|p| part_styles.get(p))
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut fill = None;
    let mut stroke = None;
    let mut stroke_width = "0".to_string();
    for p in props {
        match p.name.as_str() {
            "background" | "background-color" => {
                if let Some(c) = compose_color_value(&p.value) {
                    fill = Some(c);
                }
            }
            "border-color" => {
                if let Some(c) = compose_color_value(&p.value) {
                    stroke = Some(c);
                }
            }
            // Shares `px_or_none` rather than restating its character
            // check. Two copies of "is this a safe length" is how the
            // `sheet_text_style` sink stayed open: the guard existed, but
            // not everywhere it was needed, and nothing tied the copies
            // together.
            "border-width" => {
                if let Some(v) = px_or_none(&p.value) {
                    stroke_width = v;
                }
            }
            _ => {}
        }
    }
    PathPaint {
        fill,
        stroke,
        stroke_width,
    }
}

/// A `Canvas`'s `Modifier.size(...)` hint, bounding the given
/// coordinates. `line`/`curve` coordinates are absolute — Compose's
/// `Canvas` does not clip drawn content to its declared size by
/// default — so this is purely an implicit sizing hint for layout, not
/// a correctness requirement for the drawn geometry itself. Mirrors
/// Qt's `qml_shape_bounding_box_lines` and Flutter's
/// `path_bounding_size`.
fn path_bounding_size(xs: &[f64], ys: &[f64]) -> (f64, f64) {
    let w = xs.iter().copied().fold(0.0_f64, f64::max);
    let h = ys.iter().copied().fold(0.0_f64, f64::max);
    (w, h)
}

/// True when any `Path` node in the tree has a `kind` other than
/// `circle` (i.e. needs a `Canvas` + Compose's own `graphics.Path`/
/// `Stroke` — `circle` draws via `.background`/`.border` +
/// `CircleShape` instead, no `Canvas` involved). Mirrors Qt's
/// `tree_needs_shapes_import`.
fn tree_needs_path_canvas(node: &LayoutNode) -> bool {
    if node.tag == "Path" && find_keyword_prop(node, "kind").as_deref() != Some("circle") {
        return true;
    }
    node.children.iter().any(tree_needs_path_canvas)
}

/// One `Path` geometry coordinate: a literal number, or a Kotlin `Float`
/// expression for a bound one.
///
/// Bound coordinates are how a `For` draws data — SpiceWorkbench's waveform
/// is `For ( each: slot: waveform-segments , as: segment ) { Path (kind:
/// line, x1: ( segment[0] ), …) }` — so a literal-only `Path` cannot render
/// any plot (#16926). A composable re-runs when its parameters change, so a
/// bound coordinate is simply an expression where the literal would go:
///
/// | Authored            | Kotlin                     |
/// |---------------------|----------------------------|
/// | `x1: 28`            | `28f`                      |
/// | `x1: slot: start-x` | `(startX).toFloat()`       |
/// | `x1: ( seg[0] )`    | `(seg[0]).toFloat()`       |
///
/// `.toFloat()` is defined on every Kotlin `Number`, so a `Double` slot or
/// list element and an `Int` index expression both convert. A value that is
/// not finite (a diverged simulation's `NaN` or `Infinity`) becomes `0f`, the
/// posture UI36 takes for live numbers, since an infinite `.dp` cannot be
/// laid out. Literals are
/// written as `Float` (`28f`) in bound contexts, because Kotlin's `maxOf`
/// and arithmetic do not mix `Int` and `Float` arguments implicitly.
#[derive(Debug, Clone)]
enum PathCoord {
    Literal(f64),
    Bound(String),
}

impl PathCoord {
    /// The value as a Kotlin `Float` expression.
    fn kotlin_float(&self) -> String {
        match self {
            PathCoord::Literal(n) => format!("{n}f"),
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

/// `(e).toFloat()` as Kotlin source, with a non-finite result replaced by `0f`.
fn kotlin_finite_float(expression: &str) -> String {
    format!("({expression}).toFloat().let {{ if (it.isFinite()) it else 0f }}")
}

/// A circle's radius: like [`required_path_coord`], but a bound radius is
/// also floored at `0f`, since a negative size is not a shape.
fn required_path_radius(
    node: &LayoutNode,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<PathCoord, PipelineEmitError> {
    Ok(match required_path_coord(node, "r", for_payload)? {
        PathCoord::Bound(expr) => PathCoord::Bound(format!("({expr}).coerceAtLeast(0f)")),
        literal => literal,
    })
}

/// Read a required `Path` geometry prop, e.g. `cx`/`cy`/`r`/`x1`, as a
/// literal or a binding (see [`PathCoord`]). A missing prop is still a clear
/// compile error, never a silent `0`.
///
/// An expression goes through [`compose_collection_index_expr`], the same
/// route `Text` content takes, so `xs[i]` inside a `For` indexes with the
/// loop's `Int` shadow rather than its `Double` binding.
fn required_path_coord(
    node: &LayoutNode,
    prop_name: &str,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<PathCoord, PipelineEmitError> {
    match find_prop_value(node, prop_name) {
        Some(LayoutPropValue::Number(n)) => Ok(PathCoord::Literal(*n)),
        Some(LayoutPropValue::SlotRef(slot)) => {
            let field = to_camel_case_first_lower(slot);
            validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            Ok(PathCoord::Bound(kotlin_finite_float(&field)))
        }
        Some(LayoutPropValue::Expr(expression)) if !expression.trim().is_empty() => {
            let lowered = compose_collection_index_expr(expression.trim(), for_payload);
            Ok(PathCoord::Bound(kotlin_finite_float(&lowered)))
        }
        _ => Err(PipelineEmitError::UnknownPrimitive(format!(
            "Path missing required numeric prop '{prop_name}:'"
        ))),
    }
}

/// The `Modifier.size(w.dp, h.dp)` arguments bounding the coordinates.
///
/// All-literal geometry keeps [`path_bounding_size`]'s numbers, so it lowers
/// byte-identically to before bindings existed. A bound coordinate folds the
/// extent at run time with `maxOf`, from `0f` as the literal helper folds
/// from `0.0`.
fn path_bounding_size_kotlin(xs: &[PathCoord], ys: &[PathCoord]) -> (String, String) {
    if let (Some(xs), Some(ys)) = (PathCoord::all_literal(xs), PathCoord::all_literal(ys)) {
        let (w, h) = path_bounding_size(&xs, &ys);
        return (format!("{w}.dp"), format!("{h}.dp"));
    }
    let extent = |coords: &[PathCoord]| {
        let parts: Vec<String> = coords.iter().map(PathCoord::kotlin_float).collect();
        format!("maxOf(0f, {}).dp", parts.join(", "))
    };
    (extent(xs), extent(ys))
}

/// `Path [name] (kind: circle|line|curve, ...)` → a native Compose
/// lowering. UI39 §3.1's four shape kinds; `arc` is a stretch goal not
/// implemented in this PR — falls through to a named "not yet
/// supported" error, matching the XAML/Qt/Flutter lowerings' posture
/// for the same gap.
///
/// `circle` reuses `Modifier.background(color, CircleShape)` +
/// `Modifier.border(width, color, CircleShape)` directly — Compose's
/// `CircleShape` plus the ALREADY-unconditionally-imported
/// `.background`/`.border` modifiers match `background`/
/// `border-color`+`border-width` 1:1, the same reuse Qt's `Rectangle`
/// and Flutter's `BoxDecoration(shape: BoxShape.circle)` lowerings made
/// for the same shape. `line`/`curve` have no equivalent native
/// declarative widget, so they lower to a `Canvas` drawing a Compose
/// `graphics.Path` built via `moveTo`/`lineTo`/`quadraticBezierTo`,
/// using absolute, un-offset canvas coordinates — mirrors Qt's
/// `ShapePath` and Flutter's `CustomPaint` painters.
///
/// Positioning `circle`'s authored center is notably SIMPLER than the
/// Flutter lowering's `Positioned`/`direct_stack_child` dance: Compose's
/// `Modifier.offset(x, y)` shifts a composable's painted position
/// relative to wherever normal layout would place it and is legal on
/// ANY composable regardless of its parent's type — unlike Flutter's
/// `Positioned`, which only type-checks (and only avoids a runtime
/// panic) as a *direct* `Stack` child. So `circle` always emits
/// `Modifier.offset(x = (cx - r).dp, y = (cy - r).dp)` unconditionally;
/// inside a `Box` (`Stack`'s Compose lowering — see the `"Box" | "Stack"`
/// arm in `emit_compose_tree`, whose children default to
/// `Alignment.TopStart`), that offset lands at the exact authored
/// pixel center, the same absolute-positioning outcome XAML's `Margin`
/// and Qt's implicit-`Item` `x`/`y` give in any panel.
fn emit_path(
    node: &LayoutNode,
    depth: usize,
    part_styles: &PartStyleMap,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner = "    ";
    let paint = path_paint(node, part_styles);
    let kind = find_keyword_prop(node, "kind").ok_or_else(|| {
        PipelineEmitError::UnknownPrimitive("Path missing required prop 'kind:'".to_string())
    })?;

    match kind.as_str() {
        "circle" => {
            let cx = required_path_coord(node, "cx", for_payload)?;
            let cy = required_path_coord(node, "cy", for_payload)?;
            let r = required_path_radius(node, for_payload)?;
            // All-literal geometry keeps its computed numbers; any binding
            // writes the same arithmetic as a Kotlin `Float` expression.
            let (left, top) = match PathCoord::all_literal(&[cx.clone(), cy.clone(), r.clone()]) {
                Some(v) => (format!("{}.dp", v[0] - v[2]), format!("{}.dp", v[1] - v[2])),
                None => (
                    format!("({} - {}).dp", cx.kotlin_float(), r.kotlin_float()),
                    format!("({} - {}).dp", cy.kotlin_float(), r.kotlin_float()),
                ),
            };
            let d = match &r {
                PathCoord::Literal(r) => format!("{}.dp", 2.0 * r),
                PathCoord::Bound(_) => format!("(2f * {}).dp", r.kotlin_float()),
            };
            let mut modifier = format!(
                "Modifier\n{pad}{inner}.offset(x = {left}, y = {top})\n{pad}{inner}.size({d})"
            );
            if let Some(fill) = &paint.fill {
                modifier.push_str(&format!("\n{pad}{inner}.background({fill}, CircleShape)"));
            }
            if let Some(stroke) = &paint.stroke {
                modifier.push_str(&format!(
                    "\n{pad}{inner}.border({}.dp, {stroke}, CircleShape)",
                    paint.stroke_width
                ));
            }
            Ok(format!("{pad}Box(modifier = {modifier})\n"))
        }
        "line" => {
            let x1 = required_path_coord(node, "x1", for_payload)?;
            let y1 = required_path_coord(node, "y1", for_payload)?;
            let x2 = required_path_coord(node, "x2", for_payload)?;
            let y2 = required_path_coord(node, "y2", for_payload)?;
            let (w, h) =
                path_bounding_size_kotlin(&[x1.clone(), x2.clone()], &[y1.clone(), y2.clone()]);
            let (x1, y1, x2, y2) = (
                x1.kotlin_float(),
                y1.kotlin_float(),
                x2.kotlin_float(),
                y2.kotlin_float(),
            );
            let mut out = format!(
                "{pad}Canvas(modifier = Modifier.size({w}, {h})) {{\n\
                 {pad}{inner}val path = Path().apply {{\n\
                 {pad}{inner}{inner}moveTo({x1}, {y1})\n\
                 {pad}{inner}{inner}lineTo({x2}, {y2})\n\
                 {pad}{inner}}}\n"
            );
            if let Some(fill) = &paint.fill {
                out.push_str(&format!(
                    "{pad}{inner}drawPath(path = path, color = {fill})\n"
                ));
            }
            if let Some(stroke) = &paint.stroke {
                out.push_str(&format!(
                    "{pad}{inner}drawPath(path = path, color = {stroke}, style = Stroke(width = {}f))\n",
                    paint.stroke_width
                ));
            }
            out.push_str(&format!("{pad}}}\n"));
            Ok(out)
        }
        "curve" => {
            let x1 = required_path_coord(node, "x1", for_payload)?;
            let y1 = required_path_coord(node, "y1", for_payload)?;
            let cx = required_path_coord(node, "cx", for_payload)?;
            let cy = required_path_coord(node, "cy", for_payload)?;
            let x2 = required_path_coord(node, "x2", for_payload)?;
            let y2 = required_path_coord(node, "y2", for_payload)?;
            let (w, h) = path_bounding_size_kotlin(
                &[x1.clone(), cx.clone(), x2.clone()],
                &[y1.clone(), cy.clone(), y2.clone()],
            );
            let (x1, y1, cx, cy, x2, y2) = (
                x1.kotlin_float(),
                y1.kotlin_float(),
                cx.kotlin_float(),
                cy.kotlin_float(),
                x2.kotlin_float(),
                y2.kotlin_float(),
            );
            let mut out = format!(
                "{pad}Canvas(modifier = Modifier.size({w}, {h})) {{\n\
                 {pad}{inner}val path = Path().apply {{\n\
                 {pad}{inner}{inner}moveTo({x1}, {y1})\n\
                 {pad}{inner}{inner}quadraticBezierTo({cx}, {cy}, {x2}, {y2})\n\
                 {pad}{inner}}}\n"
            );
            if let Some(fill) = &paint.fill {
                out.push_str(&format!(
                    "{pad}{inner}drawPath(path = path, color = {fill})\n"
                ));
            }
            if let Some(stroke) = &paint.stroke {
                out.push_str(&format!(
                    "{pad}{inner}drawPath(path = path, color = {stroke}, style = Stroke(width = {}f))\n",
                    paint.stroke_width
                ));
            }
            out.push_str(&format!("{pad}}}\n"));
            Ok(out)
        }
        "arc" => Err(PipelineEmitError::UnknownPrimitive(
            "Path kind 'arc' is not yet supported by the Compose emitter (deferred per spec PR sequence)".to_string(),
        )),
        other => Err(PipelineEmitError::UnknownPrimitive(format!(
            "Path kind '{other}' is not a recognized shape kind (expected circle, line, curve, or arc)"
        ))),
    }
}

/// Per-property "bucket" — collects the base value and per-state
/// overrides for one logical mosstyle property.  `state_values[i]`
/// holds the lowered Kotlin value (or `None`) for `state_layers[i]`.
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
    /// emit nothing.
    fn empty(&self) -> bool {
        self.base.is_none() && !self.any_state_set
    }
    /// Whether two buckets resolve to the same value in every layer.
    ///
    /// Used to collapse four equal padding edges back to one `.padding(n.dp)`.
    /// Comparing resolved values rather than "was it set" matters: an edge set
    /// only by the `padding` shorthand and one set again to the same number by
    /// `padding-top` are equivalent and should not force the per-edge form.
    fn same_values_as(&self, other: &PropBucket) -> bool {
        self.base == other.base && self.state_values == other.state_values
    }
}

/// Fold a [`PropBucket`] into a Kotlin expression string.
///
/// * Base-only → the raw base value.
/// * State-only or state+base → a nested `if/else`, with the LAST state
///   layer as the OUTERMOST condition.  Shape:
///   `if (condN) valN else if (condN-1) valN-1 else ... base_or_default`.
///
/// When a layer doesn't override this property, its branch collapses
/// into the next layer down (or the base) — no `if (c) base else base`.
fn layer_value(
    bucket: &PropBucket,
    state_layers: &[StateLayer],
    default_when_unset: &str,
) -> String {
    let mut inner = bucket
        .base
        .clone()
        .unwrap_or_else(|| default_when_unset.to_string());
    // First→last so the last layer wraps all earlier ones (outermost,
    // highest precedence).  Kotlin `if/else` is an expression, so this
    // composes right-associatively into the `else` arm.
    for (i, layer) in state_layers.iter().enumerate() {
        let v = bucket.state_values[i]
            .clone()
            .unwrap_or_else(|| inner.clone());
        if v == inner {
            continue;
        }
        inner = format!("if {} {} else {}", layer.cond_expr, v, inner);
    }
    inner
}

/// Fold a numeric CSS value and parenthesize layered expressions before the
/// Compose unit extension is appended.
///
/// Without the parentheses, `if (size == "lg") 12 else 8.dp` gives only the
/// fallback arm a `Dp` type. Kotlin then infers `Comparable<*>`, which cannot
/// be passed to `padding`, `width`, or the other unit-typed APIs.
fn numeric_layer_value(
    bucket: &PropBucket,
    state_layers: &[StateLayer],
    default_when_unset: &str,
) -> String {
    let value = layer_value(bucket, state_layers, default_when_unset);
    if bucket.any_state_set {
        format!("({value})")
    } else {
        value
    }
}

/// The two `elevation` tiers (UI41, issue #12028 item 1), mapped to a
/// Compose `Modifier.shadow` elevation. `androidx.compose.ui.draw.shadow`
/// takes a `Dp` directly (not a CSS-shaped blur/spread/color/opacity
/// value) — same shape as XAML's `ThemeShadow` Z-depth — so each tier is a
/// fixed `Dp` constant, not a reproduction of any authored `box-shadow`
/// value. Numbers match `mosaic-emit-xaml`'s `ElevationTier::translation_z`
/// so a `raised`/`overlay` part reads the same "how far off the surface"
/// intent on both backends.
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
    fn dp(self) -> &'static str {
        match self {
            ElevationTier::Raised => "4",
            ElevationTier::Overlay => "16",
        }
    }
}

/// Read a part's `elevation` prop (UI41, issue #12028 item 1) — the signal
/// that this element wants a native `Modifier.shadow`. mosstyle's
/// `validate()` already restricts `elevation` to exactly `raised`/`overlay`
/// before this emitter ever sees it (any other value is a hard compile
/// error), so an unrecognized value here is treated defensively as "no
/// elevation" rather than panicking. Base props only — matches
/// `mosaic-emit-xaml`'s `part_elevation_tier`; no real part conditions
/// elevation on a state today.
fn part_elevation_tier(base_props: &[StyleProp]) -> Option<ElevationTier> {
    let value = base_props
        .iter()
        .find(|p| p.name == "elevation")?
        .value
        .as_str();
    elevation_tier_for_value(value)
}

/// The Compose styling derived from a part's base props + state layers,
/// split into the two places it lands:
///   * `modifier` — the `.background/.border/.width/.height/.padding`
///     chain spliced into the container's `Modifier`.
///   * `content_alignment` — the `Box`'s `contentAlignment` argument
///     (from `text-align`), or `None`.
///   * `text_color` / `font` — pushed onto child `Text(...)` calls so
///     the cell's monospace/size/color render (Compose has no inherited
///     text style on a `Box`).
struct ComposeStyle {
    modifier: String,
    /// The authored background, as `(colour expression, exact modifier
    /// segment emitted for it)`.
    ///
    /// A Material `Button` paints its own container over anything
    /// `Modifier.background` puts down, so a button has to receive this
    /// through `ButtonDefaults.buttonColors` instead. Recording the exact
    /// segment lets the button emitter MOVE it rather than re-derive it,
    /// so the state-layer `if/else` chain is shared verbatim between the
    /// two channels and cannot drift.
    background: Option<(String, String)>,
    content_alignment: Option<String>,
    text_color: Option<String>,
    font_family_mono: bool,
    font_size: Option<String>,
    /// Relative text tracking expressed as a Compose `TextUnit` expression.
    letter_spacing: Option<String>,
    /// Kotlin Boolean expression deciding whether descendant text is uppercased.
    text_transform_uppercase: Option<String>,
    /// Properties this builder saw and did not lower, as `(name, value)`.
    ///
    /// Collected BY the builder rather than by a parallel list of "things
    /// Compose supports" -- a parallel list drifts the moment a property is
    /// added to one and not the other, which is the drift #12022 exists to
    /// catch.
    dropped: Vec<(String, String)>,
    /// Authored `gap`, in dp, for a Column/Row `Arrangement.spacedBy` (#14804).
    gap: Option<String>,
    /// Authored `justify-content`, for the main-axis arrangement (#14834).
    justify_content: Option<String>,
    /// Authored `align-items` / `align`, for the cross-axis alignment (#14834).
    align_items: Option<String>,
    /// Compose `FontWeight.*` expression for an authored `font-weight` (#14810).
    font_weight: Option<String>,
}

/// Build the [`ComposeStyle`] for a part from its base props + state
/// layers, with an optional injected column-width expression.
///
/// ## Property → Modifier table
///
/// | Mosstyle property              | Compose                                              |
/// |--------------------------------|------------------------------------------------------|
/// | `width: Npx` / injected        | `.width(N.dp)` / `.width(columnWidths[_kotlinIdxc].dp)` |
/// | `height: Npx`                  | `.height(N.dp)`                                       |
/// | `elevation: raised\|overlay`   | `.shadow(4.dp)` / `.shadow(16.dp)` (UI41, #12028 item 1) |
/// | `background: <color>` (+state) | `.background(if (..) C else ..)`                     |
/// | `border-width` (+ `border-color`)| `.border(N.dp, <color>)`                           |
/// | `padding: Npx`                 | `.padding(N.dp)` (emitted LAST)                      |
/// | `text-align: left/center/right`| Box `contentAlignment = Alignment.CenterStart/Center/CenterEnd` |
/// | `color: <color>` (+state)      | child `Text(color = ..)`                            |
/// | `font-family: monospace`       | child `Text(fontFamily = FontFamily.Monospace)`     |
/// | `font-size: Npx`               | child `Text(fontSize = N.sp)`                       |
/// | `box-shadow`                   | silently skipped — `elevation` is the native-shadow-intent channel now |
/// | anything else                  | silently skipped (matches React/SwiftUI v1)         |
///
/// ## Modifier ORDER (load-bearing)
///
/// `.width` → `.height` → `.shadow` → `.background` → `.border` →
/// `.padding`. Size first so the background fills and the border strokes
/// the full cell; `.shadow` comes right after sizing and BEFORE
/// `.background`/`.border` — Compose draws a `shadow` modifier's shadow
/// layer behind whatever comes after it in the chain, so a background
/// placed after the shadow paints on top of it instead of clipping it
/// (confirmed against the real `org.jetbrains.compose` 1.6.11 toolchain —
/// see the CHANGELOG entry for this PR); padding LAST so the content
/// insets inside the bordered box.
///
/// ## `injected_width`
///
/// When `Some(expr)` (a Kotlin expression such as
/// `columnWidths[_kotlinIdxc]`), `.width(<expr>.dp)` is emitted and
/// takes precedence over any `width` from the part's own props.
fn compose_box_style(
    base_props: &[StyleProp],
    state_layers: &[StateLayer],
    injected_width: Option<&str>,
    chain_indent: usize,
    // The inherited (sheet) text color this part sits under, used as the
    // fall-back arm of the foreground `if/else` so a cell whose part only
    // declares a `state selected { color: ... }` (no base color) keeps
    // the sheet's color in the non-selected case rather than
    // `Color.Unspecified`.
    inherited_text_color: Option<&str>,
) -> ComposeStyle {
    let cpad = " ".repeat(chain_indent);
    /// The normalised `text-align` keyword -- `start`, `center` or `end`.
    ///
    /// Deliberately NOT the rendered Compose argument. Which argument it
    /// becomes depends on the composable, which this function cannot see
    /// (#14839); rendering happens in `container_alignment_arguments`.
    fn content_alignment(v: &str) -> Option<&'static str> {
        match v.trim() {
            "left" | "start" => Some("start"),
            "center" => Some("center"),
            "right" | "end" => Some("end"),
            _ => None,
        }
    }

    fn letter_spacing_em(v: &str) -> Option<String> {
        let value = v.trim().trim_matches('"').trim();
        let number = if value == "0" {
            0.0
        } else {
            value.strip_suffix("em")?.trim().parse::<f64>().ok()?
        };
        if !number.is_finite() {
            return None;
        }
        Some(((number * 1_000_000.0).round() / 1_000_000.0).to_string())
    }

    let layer_count = state_layers.len();
    let mut width = PropBucket::new(layer_count);
    let mut max_width = PropBucket::new(layer_count);
    let mut height = PropBucket::new(layer_count);
    let mut min_height = PropBucket::new(layer_count);
    // `100vh`/`100%` is not a number, so it cannot live in a PropBucket
    // alongside the dp values (#14837).
    let mut min_height_fills = false;
    // One bucket per edge rather than one for `padding`. CSS directional
    // padding OVERRIDES the shorthand for that edge, and Compose's
    // `padding(start=, top=, end=, bottom=)` overload expresses exactly that,
    // so the four edges are resolved here and emitted as one call. When all
    // four agree -- the common case -- emission collapses back to
    // `.padding(n.dp)`, byte-identical to previous output.
    let mut padding_top = PropBucket::new(layer_count);
    let mut padding_bottom = PropBucket::new(layer_count);
    let mut padding_start = PropBucket::new(layer_count);
    let mut padding_end = PropBucket::new(layer_count);
    let mut background = PropBucket::new(layer_count);
    let mut foreground = PropBucket::new(layer_count);
    let mut font_size = PropBucket::new(layer_count);
    let mut font_family_mono = PropBucket::new(layer_count);
    let mut letter_spacing = PropBucket::new(layer_count);
    let mut text_transform_uppercase = PropBucket::new(layer_count);
    let mut border_width = PropBucket::new(layer_count);
    let mut border_color = PropBucket::new(layer_count);
    // UI79 -- `dashed`/`dotted`; `None` means the solid `Modifier.border`.
    let mut border_dash: Option<String> = None;
    // `border-style: none` suppresses the border entirely.
    let mut border_none = false;
    // UI79 -- per-edge borders. `Modifier.border` draws all four edges and
    // has no per-edge form, so each authored edge is DRAWN, not configured.
    // Indexed [top, right, bottom, left], the CSS order.
    let mut edge_width: Vec<PropBucket> = (0..4).map(|_| PropBucket::new(layer_count)).collect();
    let mut edge_color: Vec<PropBucket> = (0..4).map(|_| PropBucket::new(layer_count)).collect();
    let mut opacity = PropBucket::new(layer_count);

    // `text-align` is a static layout concern — base-only (a per-state
    // alignment flip is never needed for the table/spreadsheet cases
    // this v1 targets).
    let mut text_align: Option<&'static str> = None;
    let mut radius: Option<String> = None;
    let mut font_weight: Option<String> = None;
    let mut dropped: Vec<(String, String)> = Vec::new();
    let mut gap: Option<String> = None;
    let mut justify_content: Option<String> = None;
    let mut align_items: Option<String> = None;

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
            // #14833. A ceiling, so `widthIn(max = ..)` rather than
            // `width(..)`: it caps a container that would otherwise fill,
            // without pinning one that is narrower.
            //
            // Six of the eight backends already lower this -- html, react,
            // webcomponent, SwiftUI, Qt and XAML, all measured on a minimal
            // two-node probe rather than assumed. Compose and Flutter were the
            // two that did not, and Engram authors it on all seven of its
            // screens (760px-1100px), so its study screen is a reading column
            // that ran the full width of the window.
            //
            // Deliberately NO alignment alongside it. The web backends emit
            // `max-width` with no `margin: auto`, so the capped box sits at its
            // parent's start; `widthIn` does the same. Centring is a separate
            // authored decision and adding it here would make Compose disagree
            // with the six backends that already work.
            "max-width" => {
                if let Some(v) = px_or_none(&p.value) {
                    set(&mut max_width, v);
                }
            }
            "height" => {
                if let Some(v) = px_or_none(&p.value) {
                    set(&mut height, v);
                }
            }
            // #14837. A floor, not a size -- so it is `heightIn(min = ..)`
            // rather than `height(..)`, and it composes with an authored
            // `height` instead of replacing it.
            //
            // `100vh`/`100%` is the case that matters: three products author
            // it on their app shell to mean "fill the window", and all three
            // were dropped. Engram's composition root measured 1280x776 in a
            // 1280x900 window, with rows 776..899 at alpha 0 -- genuinely
            // unpainted rather than painted in some other colour.
            //
            // Compose has no viewport unit, so `fillMaxHeight()` fills the
            // PARENT. On an app shell the parent is the window and the two
            // agree; nested, they would not. Approximation named rather than
            // hidden -- and the alternative is what shipped, which was
            // nothing at all.
            "min-height" if layer_idx.is_none() => match p.value.trim().trim_matches('"') {
                "100vh" | "100%" => min_height_fills = true,
                other => {
                    if let Some(v) = px_or_none(other) {
                        // A zero floor constrains nothing; emitting it would
                        // be noise in every chain that carries one.
                        if v.trim() != "0" {
                            set(&mut min_height, v);
                        }
                    }
                }
            },
            // The shorthand seeds every edge. Authored order is preserved, so
            // `padding-top: 12; padding: 8` gives 8 everywhere and
            // `padding: 8; padding-top: 12` gives 12 on top -- both matching
            // CSS, with no precedence table.
            "padding" => {
                if let Some(v) = px_or_none(&p.value) {
                    set(&mut padding_top, v.clone());
                    set(&mut padding_bottom, v.clone());
                    set(&mut padding_start, v.clone());
                    set(&mut padding_end, v);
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
            // left/right lower to start/end rather than fixed sides, so a
            // right-to-left layout mirrors them the way every other Compose
            // padding does.
            "padding-left" => {
                if let Some(v) = px_or_none(&p.value) {
                    set(&mut padding_start, v);
                }
            }
            "padding-right" => {
                if let Some(v) = px_or_none(&p.value) {
                    set(&mut padding_end, v);
                }
            }
            "background" | "background-color" => {
                if let Some(c) = compose_color_value(&p.value) {
                    set(&mut background, c);
                }
            }
            "color" => {
                if let Some(c) = compose_color_value(&p.value) {
                    set(&mut foreground, c);
                }
            }
            "font-size" => {
                if let Some(v) = px_or_none(&p.value) {
                    set(&mut font_size, v);
                }
            }
            "font-family" => {
                if p.value.trim() == "monospace" {
                    set(&mut font_family_mono, "true".to_string());
                }
            }
            "letter-spacing" => {
                if let Some(v) = letter_spacing_em(&p.value) {
                    set(&mut letter_spacing, v);
                } else {
                    dropped.push((p.name.clone(), p.value.clone()));
                }
            }
            "text-transform" => match p.value.trim().trim_matches('"') {
                "uppercase" => set(&mut text_transform_uppercase, "true".to_string()),
                "none" => set(&mut text_transform_uppercase, "false".to_string()),
                _ => dropped.push((p.name.clone(), p.value.clone())),
            },
            "border-width" => {
                if let Some(v) = px_or_none(&p.value) {
                    set(&mut border_width, v);
                }
            }
            "border-color" => {
                if let Some(c) = compose_color_value(&p.value) {
                    set(&mut border_color, c);
                }
            }
            // UI79 -- a non-solid border is DRAWN, because
            // `Modifier.border` has no dash. Captured base-only: a border
            // that changes dash pattern per state is not a thing anyone
            // authors, and `drawBehind` takes a value, not a layer stack.
            "border-style" if layer_idx.is_none() => {
                let raw = p.value.trim().trim_matches('"');
                match raw {
                    "dashed" | "dotted" => border_dash = Some(raw.to_string()),
                    // `none` means NO border, so it must suppress one that
                    // `border-width` would otherwise draw. Consuming it
                    // without acting would be worse than the old drop: the
                    // report would fall silent while a border still
                    // painted.
                    "none" => border_none = true,
                    "solid" => {}
                    _ => dropped.push((p.name.clone(), p.value.clone())),
                }
            }
            // UI79 -- `border-{top,right,bottom,left}-{width,color}`.
            //
            // `-style` is deliberately NOT handled here: `solid` is the only
            // style this draws, so letting a `dashed` fall through to the
            // catch-all keeps it REPORTED rather than silently drawn solid
            // (UI79 §3 rule 2).
            name if per_edge_border(name).is_some() => {
                let (edge, which) = per_edge_border(name).unwrap();
                match which {
                    "width" => {
                        if let Some(v) = px_or_none(&p.value) {
                            set(&mut edge_width[edge], v);
                        }
                    }
                    _ => {
                        if let Some(c) = compose_color_value(&p.value) {
                            set(&mut edge_color[edge], c);
                        }
                    }
                }
            }
            // #14810 — 318 occurrences in TaskApp alone, every one discarded,
            // so every rounded surface rendered square while the strict
            // native-complete profile reported zero degradations.
            "border-radius" if layer_idx.is_none() => {
                if let Some(v) = px_or_none(&p.value) {
                    radius = Some(v);
                }
            }
            // #14810 — 48 occurrences in TaskApp, every one discarded, so every
            // bold label rendered at regular weight. This is NOT a missing
            // modifier: Compose's Text takes fontWeight as an ARGUMENT, so it
            // threads through the text style rather than the box chain.
            "font-weight" if layer_idx.is_none() => {
                if let Some(w) = compose_font_weight(&p.value) {
                    font_weight = Some(w);
                }
            }
            // #14804 — `gap` reached the lattice IR and died here, in the
            // `_ => {}` arm below. 178 declarations across 27 stylesheets,
            // discarded in silence while the strict native-complete profile
            // reported zero degradations.
            // #14836 — recorded as a candidate drop here because whether it
            // reaches a composable depends on the tag, which this function
            // cannot see; `dropped_style_properties_in_layout` filters it
            // out for the Row/Column that do wrap.
            "flex-wrap" if layer_idx.is_none() => {
                dropped.push((p.name.clone(), p.value.clone()));
            }
            "gap" if layer_idx.is_none() => {
                if let Some(v) = px_or_none(&p.value) {
                    gap = Some(v);
                }
            }
            // #14834 — captured here but STILL recorded as dropped below,
            // because whether they reach an argument depends on the
            // composable the part is used on, which this function cannot
            // see. `dropped_style_properties_in_layout` filters them out
            // for the containers that do carry them.
            "justify-content" if layer_idx.is_none() => {
                justify_content = Some(p.value.trim().to_string());
                dropped.push((p.name.clone(), p.value.clone()));
            }
            "align-items" | "align" if layer_idx.is_none() => {
                align_items = Some(p.value.trim().to_string());
                dropped.push((p.name.clone(), p.value.clone()));
            }
            // `flex-grow` is consumed by `compose_row_weight`, not here, so
            // falling to `_` reported every usable one as a drop -- 6 against
            // 6 `.weight(..)` calls actually emitted. Report only values the
            // lowering cannot use.
            //
            // KNOWN LIMIT: `compose_row_weight` applies only to Row children.
            // A usable `flex-grow` on a non-Row child IS discarded and is not
            // reported here, because this reporter is per-part and has no node
            // context to tell the two apart. Under-reporting that case is the
            // lesser error -- see #14810.
            "flex-grow" => {
                if flex_grow_weight(&p.value).is_none() {
                    dropped.push((p.name.clone(), p.value.clone()));
                }
            }
            // `elevation` is consumed by `part_elevation_tier` straight from
            // the base props, not through this match -- so falling to `_`
            // below reported every handled one as a drop. Acknowledge the
            // values the lowering recognises, and record only the rest, which
            // genuinely are discarded (#14810).
            "elevation" => {
                if elevation_tier_for_value(&p.value).is_none() {
                    dropped.push((p.name.clone(), p.value.clone()));
                }
            }
            // #14708 — `opacity` is what UI57's `state disabled` treatment is
            // built on, so dropping it meant a disabled control dimmed on five
            // backends and not on this one. A PropBucket (not a plain Option)
            // because the value that matters is almost always state-layered:
            // `state disabled { opacity : $opacity-disabled ; }`.
            "opacity" => {
                if let Some(v) = px_or_none(&p.value) {
                    // The Float suffix goes on each VALUE, not on the
                    // assembled expression: a state-layered opacity becomes
                    // `(if (..) 0.4 else 1)`, and Kotlin cannot suffix a
                    // parenthesised expression -- `(...)f` does not parse.
                    // Caught by compiling the generated Kotlin; the emitter's
                    // own string assertions were perfectly happy with it.
                    set(&mut opacity, format!("{v}f"));
                }
            }
            "text-align" if layer_idx.is_none() => {
                if let Some(a) = content_alignment(&p.value) {
                    text_align = Some(a);
                }
            }
            // border-style, border-collapse, outline, width:100% — skipped.
            other => dropped.push((other.to_string(), p.value.clone())),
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

    // ----- Modifier chain (order is load-bearing — see doc comment) ---
    let mut modifier = String::new();

    // .width — injected column width wins over the part's own `width`.
    if let Some(iw) = injected_width {
        modifier.push_str(&format!("\n{cpad}.width({iw}.dp)"));
    } else if !width.empty() {
        let expr = numeric_layer_value(&width, state_layers, "0");
        modifier.push_str(&format!("\n{cpad}.width({expr}.dp)"));
    }

    // .widthIn — the ceiling, and then a fill UP TO it.
    //
    // The order is load-bearing and NOT symmetric. Measured, because the
    // reverse looked equally correct and is not: `.fillMaxWidth()` first sets
    // minWidth = maxWidth = the incoming max, and `.widthIn(max = 980.dp)`
    // then cannot lower the max below that min -- Compose coerces, the floor
    // wins, and Engram's screens still rendered at the full 1208px with the
    // modifier present in the emitted Kotlin.
    //
    // This way round, `widthIn` clamps the incoming max to 980 and
    // `fillMaxWidth` fills to the clamped value.
    //
    // The fill is emitted HERE rather than left to the container default,
    // because that default is prepended and would land on the wrong side. A
    // `max-width` is a ceiling, not a width, so without a fill the container
    // wraps its content -- which is also wrong: in CSS a block with
    // `max-width: 980px` fills its parent up to 980.
    if !max_width.empty() {
        let expr = numeric_layer_value(&max_width, state_layers, "0");
        modifier.push_str(&format!(
            "\n{cpad}.widthIn(max = {expr}.dp)\n{cpad}.fillMaxWidth()"
        ));
    }

    // .height — an exact size, then the `min-height` floor beneath it.
    if !height.empty() {
        let expr = numeric_layer_value(&height, state_layers, "0");
        modifier.push_str(&format!("\n{cpad}.height({expr}.dp)"));
    }
    if min_height_fills {
        modifier.push_str(&format!("\n{cpad}.fillMaxHeight()"));
    } else if !min_height.empty() {
        let expr = numeric_layer_value(&min_height, state_layers, "0");
        modifier.push_str(&format!("\n{cpad}.heightIn(min = {expr}.dp)"));
    }

    // .alpha — FIRST of the drawing modifiers, so it covers the background,
    // the border and the content alike. Applying it later would fade only
    // what follows it in the chain, which is a subtly different picture from
    // the one the author asked for (#14708).
    if !opacity.empty() {
        let expr = numeric_layer_value(&opacity, state_layers, "1f");
        modifier.push_str(&format!("\n{cpad}.alpha({expr})"));
    }

    // #14810 — the authored corner shape, threaded through every modifier
    // that takes one: `background`, `border` and `shadow` each accept a
    // shape, and `clip` bounds the CHILDREN. Passing it to only some of them
    // is visibly wrong in a different way each time.
    let shape = radius
        .as_ref()
        .map(|r| format!("RoundedCornerShape({r}.dp)"));
    let shape_arg = shape
        .as_ref()
        .map(|s| format!(", {s}"))
        .unwrap_or_default();

    // .shadow — UI41, #12028 item 1. Base-only (see `part_elevation_tier`);
    // must come before `.background`/`.border` so the shadow layer isn't
    // painted over by them (see the Modifier ORDER doc comment above).
    if let Some(tier) = part_elevation_tier(base_props) {
        modifier.push_str(&format!("\n{cpad}.shadow({}.dp{shape_arg})", tier.dp()));
    }

    // .clip — bounds the children. `background`/`border` take the shape
    // themselves, so this is about content not overflowing the rounded
    // corners. After `.shadow`, because clipping first would clip the shadow.
    if let Some(shape) = &shape {
        modifier.push_str(&format!("\n{cpad}.clip({shape})"));
    }

    // .background — fills the sized box.  State that overrides
    // background where there is no base value gets `Color.Transparent`
    // in the "no value" branch (the Compose default for an unstyled box).
    let mut background_record = None;
    if !background.empty() {
        let expr = layer_value(&background, state_layers, "Color.Transparent");
        let segment = format!("\n{cpad}.background({expr}{shape_arg})");
        modifier.push_str(&segment);
        background_record = Some((expr, segment));
    }

    // .border — needs at least the width.  Default color `Color.Gray`
    // when only the width is set.
    //
    // `border-width: 0` means NO border, and Compose disagrees about that:
    // `Dp.Hairline` IS `0.dp`, so `Modifier.border(0.dp, ..)` asks for a
    // hairline -- a one-pixel stroke that survives any density -- rather
    // than for nothing. And it asks for it in `Color.Gray`, because a part
    // that declares no width declares no colour either, so the unauthored
    // default below is what gets painted. Trestle emitted 59 of these.
    //
    // Only a STATICALLY zero width is dropped. A state layer that raises the
    // width off zero makes `numeric_layer_value` emit a runtime `if`, which
    // is not the literal "0" and still gets its border -- so this cannot
    // silence a border that any state actually asks for.
    let border_w_expr = numeric_layer_value(&border_width, state_layers, "0");
    if !border_width.empty() && !border_none && border_w_expr != "0" {
        let w_expr = border_w_expr;
        let c_expr = if border_color.empty() {
            "Color.Gray".to_string()
        } else {
            layer_value(&border_color, state_layers, "Color.Gray")
        };
        match &border_dash {
            // `Modifier.border` draws a solid stroke and takes no
            // `PathEffect`, so a dash has to be drawn. `drawRoundRect`
            // with a `Stroke` honours the authored corner radius; a plain
            // `drawRect` would square off every rounded box that dashes.
            //
            // CSS does not specify dash geometry, so these lengths are a
            // choice: 4dp on / 4dp off for `dashed`, and for `dotted` a
            // round cap with a zero-length on-segment, which is what
            // actually produces dots rather than short dashes.
            Some(kind) => {
                let radius_px = radius
                    .as_deref()
                    .map(|r| format!("{r}.dp.toPx()"))
                    .unwrap_or_else(|| "0f".to_string());
                let (intervals, cap) = if kind == "dotted" {
                    ("0f, {w}.dp.toPx() * 2".to_string(), ", cap = StrokeCap.Round")
                } else {
                    ("4.dp.toPx(), 4.dp.toPx()".to_string(), "")
                };
                let intervals = intervals.replace("{w}", &w_expr);
                modifier.push_str(&format!(
                    // `drawWithContent`, NOT `drawBehind`: this modifier
                    // is appended after `.background(..)`, and a
                    // `drawBehind` there paints UNDER the background, so
                    // the dashes were drawn and then covered. Measured --
                    // the emitted Kotlin compiled, the stroke ran, and the
                    // screenshot showed no dashes at all.
                    "\n{cpad}.drawWithContent {{ drawContent(); drawRoundRect(color = {c_expr}, cornerRadius = CornerRadius({radius_px}), style = Stroke(width = {w_expr}.dp.toPx(){cap}, pathEffect = PathEffect.dashPathEffect(floatArrayOf({intervals}), 0f))) }}"
                ));
            }
            None => {
                modifier.push_str(&format!("\n{cpad}.border({w_expr}.dp, {c_expr}{shape_arg})"))
            }
        }
    }

    // UI79 -- per-edge borders, drawn on the BORDER BOX.
    //
    // Emitted after `.border` and before `.padding`, which is what puts the
    // line outside the padding where CSS puts it. `drawRect` rather than
    // `drawLine`: a stroked line is centred on its path, so a 1px rule would
    // straddle the edge and land half outside the box. A rect states the strip
    // exactly.
    //
    // Not a sibling `HorizontalDivider`: a divider is a layout child and would
    // join the parent's arrangement, moving the content. A border must not
    // move anything.
    if edge_width.iter().any(|b| !b.empty()) {
        let mut body = String::new();
        for (idx, name) in ["top", "right", "bottom", "left"].iter().enumerate() {
            if edge_width[idx].empty() {
                continue;
            }
            let w = numeric_layer_value(&edge_width[idx], state_layers, "0");
            let c = if edge_color[idx].empty() {
                "Color.Gray".to_string()
            } else {
                layer_value(&edge_color[idx], state_layers, "Color.Gray")
            };
            let (top_left, rect_size) = match *name {
                "top" => ("Offset(0f, 0f)", "Size(size.width, mosaicEdge)"),
                "bottom" => (
                    "Offset(0f, size.height - mosaicEdge)",
                    "Size(size.width, mosaicEdge)",
                ),
                "left" => ("Offset(0f, 0f)", "Size(mosaicEdge, size.height)"),
                _ => (
                    "Offset(size.width - mosaicEdge, 0f)",
                    "Size(mosaicEdge, size.height)",
                ),
            };
            body.push_str(&format!(
                "\n{cpad}    run {{ val mosaicEdge = {w}.dp.toPx(); drawRect(color = {c}, topLeft = {top_left}, size = {rect_size}) }}"
            ));
        }
        modifier.push_str(&format!("\n{cpad}.drawBehind {{{body}\n{cpad}}}"));
    }

    // .padding — LAST so content insets inside the bordered box.
    let padding_edges = [
        ("start", &padding_start),
        ("top", &padding_top),
        ("end", &padding_end),
        ("bottom", &padding_bottom),
    ];
    if padding_edges
        .iter()
        .all(|(_, bucket)| bucket.same_values_as(&padding_top))
    {
        if !padding_top.empty() {
            let expr = numeric_layer_value(&padding_top, state_layers, "0");
            modifier.push_str(&format!("\n{cpad}.padding({expr}.dp)"));
        }
    } else {
        // Named arguments, in Compose's own declaration order. An edge with no
        // authored value is omitted rather than passed as 0.dp, because the
        // overload already defaults it to zero and naming it would claim the
        // stylesheet asked for something it did not.
        let args: Vec<String> = padding_edges
            .iter()
            .filter(|(_, bucket)| !bucket.empty())
            .map(|(name, bucket)| {
                let expr = numeric_layer_value(bucket, state_layers, "0");
                format!("{name} = {expr}.dp")
            })
            .collect();
        modifier.push_str(&format!("\n{cpad}.padding({})", args.join(", ")));
    }

    // The foreground fall-back is the inherited sheet color when one is
    // in scope; otherwise `Color.Unspecified` (Compose's "use the
    // ambient default" sentinel).
    let fg_default = inherited_text_color.unwrap_or("Color.Unspecified");
    let text_color = if foreground.empty() {
        None
    } else {
        Some(layer_value(&foreground, state_layers, fg_default))
    };
    let font_size_out = if font_size.empty() {
        None
    } else {
        Some(numeric_layer_value(&font_size, state_layers, "0"))
    };
    let letter_spacing_out = if letter_spacing.empty() {
        None
    } else {
        Some(format!(
            "{}.em",
            numeric_layer_value(&letter_spacing, state_layers, "0")
        ))
    };
    let text_transform_uppercase_out = if text_transform_uppercase.empty() {
        None
    } else {
        Some(layer_value(
            &text_transform_uppercase,
            state_layers,
            "false",
        ))
    };

    ComposeStyle {
        modifier,
        background: background_record,
        content_alignment: text_align.map(str::to_string),
        dropped,
        gap,
        justify_content,
        align_items,
        text_color,
        font_family_mono: !font_family_mono.empty(),
        font_size: font_size_out,
        letter_spacing: letter_spacing_out,
        text_transform_uppercase: text_transform_uppercase_out,
        font_weight,
    }
}

fn compose_style_for_node(
    node: &LayoutNode,
    part_styles: &PartStyleMap,
    injected_width: Option<&str>,
    chain_indent: usize,
    inherited_text_color: Option<&str>,
) -> Option<ComposeStyle> {
    if let Some(part) = &node.part_name {
        let base_props = part_styles.get(part).map(|v| v.as_slice()).unwrap_or(&[]);
        let state_layers = collect_state_layers(node, part, part_styles);
        if !base_props.is_empty() || !state_layers.is_empty() || injected_width.is_some() {
            Some(compose_box_style(
                base_props,
                &state_layers,
                injected_width,
                chain_indent,
                inherited_text_color,
            ))
        } else {
            None
        }
    } else {
        injected_width.map(|width| {
            compose_box_style(&[], &[], Some(width), chain_indent, inherited_text_color)
        })
    }
}

// =====================================================================
// Layout tree walker
// =====================================================================

/// Whether this node's font-size binding has a native Compose projection.
/// Keep degradation analysis aligned with the emitter's accepted contract.
pub fn has_native_font_size(node: &LayoutNode) -> bool {
    if !matches!(node.tag.as_str(), "Text" | "HostInput" | "HostButton" | "HostTable") {
        return false;
    }
    match find_prop_value(node, "font-size") {
        Some(LayoutPropValue::Number(n)) => n.is_finite() && *n > 0.0 && (*n as f32).is_finite() && (*n as f32) > 0.0,
        Some(LayoutPropValue::SlotRef(slot)) => validate_safe_identifier(&to_camel_case_first_lower(slot)).is_ok(),
        _ => false,
    }
}

fn validate_typography(node: &LayoutNode) -> Result<(), PipelineEmitError> {
    if find_prop_value(node, "font-size").is_some() && !has_native_font_size(node) {
        return Err(PipelineEmitError::InvalidTypography(format!(
            "{} requires a positive finite literal or safe slot on Text, HostInput, HostButton or HostTable", node.tag
        )));
    }
    for child in &node.children { validate_typography(child)?; }
    Ok(())
}

fn bound_text_style(node: &LayoutNode, mut text: TextStyleCtx) -> TextStyleCtx {
    let fallback = text.bound_size.clone().or_else(|| text.size.as_ref().map(|s| format!("{s}.sp")))
        .unwrap_or_else(|| "TextUnit.Unspecified".to_string());
    match find_prop_value(node, "font-size") {
        Some(LayoutPropValue::Number(n)) => text.bound_size = Some(format!("({n}).toFloat().sp")),
        Some(LayoutPropValue::SlotRef(slot)) => {
            let slot = to_camel_case_first_lower(slot);
            text.bound_size = Some(format!("({slot} as? Number)?.toFloat().let {{ value -> if (value != null && value.isFinite() && value > 0f) value.sp else {fallback} }}"));
        }
        _ => {}
    }
    text
}

/// Inherited text styling threaded from a HostTable's `sheet` part (and
/// overridden by a cell's own part) down to the `Text` / `BasicTextField`
/// it wraps.  Compose has NO inherited text style on a `Box` the way CSS
/// cascades `color` / `font` from a `<table>` to its `<td>`s — so the
/// emitter threads the resolved style explicitly onto each leaf text
/// call.  `color` may be a layered `if/else` expression (the cell's
/// `state selected { color: ... }` override).
#[derive(Clone, Default)]
struct TextStyleCtx {
    /// Kotlin `Color(...)` expression (possibly a layered `if/else`).
    color: Option<String>,
    /// `true` when `font-family: monospace` is in effect.
    mono: bool,
    /// Font size in CSS px (unit-stripped), threaded as `N.sp`.
    size: Option<String>,
    /// Complete TextUnit expression for a validated live binding.
    bound_size: Option<String>,
    /// Compose `TextUnit` expression for authored CSS letter spacing.
    letter_spacing: Option<String>,
    /// Kotlin Boolean expression deciding whether the displayed value is uppercased.
    text_transform_uppercase: Option<String>,
    /// Compose `FontWeight.*` expression for an authored `font-weight`.
    weight: Option<String>,
}

impl TextStyleCtx {
    /// Render the `Text(...)` argument suffix, e.g.
    /// `, color = Color(0xFF..), fontFamily = FontFamily.Monospace, fontSize = 12.sp`.
    /// Empty when no text styling is in effect.
    fn text_args(&self) -> String {
        let mut s = String::new();
        if let Some(c) = &self.color {
            s.push_str(&format!(", color = {c}"));
        }
        if self.mono {
            s.push_str(", fontFamily = FontFamily.Monospace");
        }
        if let Some(size) = &self.bound_size {
            s.push_str(&format!(", fontSize = {size}"));
        } else if let Some(sz) = &self.size {
            s.push_str(&format!(", fontSize = {sz}.sp"));
        }
        if let Some(w) = &self.weight {
            s.push_str(&format!(", fontWeight = {w}"));
        }
        if let Some(spacing) = &self.letter_spacing {
            s.push_str(&format!(", letterSpacing = {spacing}"));
        }
        s
    }

    fn text_style_expr(&self) -> Option<String> {
        let mut fields = Vec::new();
        if let Some(c) = &self.color {
            fields.push(format!("color = {c}"));
        }
        if self.mono {
            fields.push("fontFamily = FontFamily.Monospace".to_string());
        }
        if let Some(size) = &self.bound_size {
            fields.push(format!("fontSize = {size}"));
        } else if let Some(sz) = &self.size {
            fields.push(format!("fontSize = {sz}.sp"));
        }
        if let Some(w) = &self.weight {
            fields.push(format!("fontWeight = {w}"));
        }
        if let Some(spacing) = &self.letter_spacing {
            fields.push(format!("letterSpacing = {spacing}"));
        }
        if fields.is_empty() {
            None
        } else {
            Some(format!("TextStyle({})", fields.join(", ")))
        }
    }
}

/// Extract the inherited text style a HostTable's `sheet` part defines —
/// `color` / `font-family: monospace` / `font-size` — so descendant cells
/// can thread it onto their `Text`.  Returns the default (no styling)
/// when the part is absent.
fn sheet_text_style(part_styles: &PartStyleMap, part_name: &str) -> TextStyleCtx {
    let mut ctx = TextStyleCtx::default();
    if let Some(props) = part_styles.get(part_name) {
        for p in props {
            match p.name.as_str() {
                "color" => {
                    if let Some(c) = compose_color_value(&p.value) {
                        ctx.color = Some(c);
                    }
                }
                "font-family" if p.value.trim() == "monospace" => ctx.mono = true,
                // Guarded like every other `font-size` in this file. See
                // `px_or_none`: `ctx.size` is interpolated UNQUOTED into
                // `fontSize = {sz}.sp`, and `strip_css_px` alone validates
                // nothing, so this arm was a code-injection sink.
                "font-size" => {
                    if let Some(v) = px_or_none(&p.value) {
                        ctx.size = Some(v);
                    }
                }
                "letter-spacing" => {
                    let value = p.value.trim().trim_matches('"').trim();
                    let number = if value == "0" {
                        Some(0.0)
                    } else {
                        value
                            .strip_suffix("em")
                            .and_then(|v| v.trim().parse::<f64>().ok())
                    };
                    if let Some(number) = number.filter(|number| number.is_finite()) {
                        ctx.letter_spacing = Some(format!("{number}.em"));
                    }
                }
                "text-transform" => match p.value.trim().trim_matches('"') {
                    "uppercase" => ctx.text_transform_uppercase = Some("true".to_string()),
                    "none" => ctx.text_transform_uppercase = Some("false".to_string()),
                    _ => {}
                },
                _ => {}
            }
        }
    }
    ctx
}

/// Compute the text style a cell's children should wear: start from the
/// inherited sheet style, then override `color` from the cell's own part
/// (base + any `state-when-*` color layers).  Font family / size keep the
/// inherited values unless the part redefines them (the VisiCalc cell
/// part doesn't, so the sheet's monospace/12sp flow through).
fn cell_text_style(inherited: &TextStyleCtx, style: &ComposeStyle) -> TextStyleCtx {
    let mut ctx = inherited.clone();
    if let Some(c) = &style.text_color {
        ctx.color = Some(c.clone());
    }
    if style.font_family_mono {
        ctx.mono = true;
    }
    if let Some(sz) = &style.font_size {
        ctx.size = Some(sz.clone());
        ctx.bound_size = None;
    }
    if let Some(w) = &style.font_weight {
        ctx.weight = Some(w.clone());
    }
    if let Some(spacing) = &style.letter_spacing {
        ctx.letter_spacing = Some(spacing.clone());
    }
    if let Some(uppercase) = &style.text_transform_uppercase {
        ctx.text_transform_uppercase = Some(uppercase.clone());
    }
    ctx
}

/// Lower UI29-6's adaptive pane/detail primitive to Material 3's native
/// navigation-suite layout. The kernel fixes child order as pane then detail;
/// the custom `navigationSuite` slot is intentional because Mosaic's pane is
/// an arbitrary subtree rather than a list of `NavigationSuiteItem`s.
///
/// With the default `collapse: auto`, Material owns the size-class decision
/// and places the suite as a drawer, rail, or compact navigation surface.
/// `collapse: never` pins `NavigationDrawer`, the always-leading-pane shape.
#[allow(clippy::too_many_arguments)]
fn emit_host_navigation_split(
    node: &LayoutNode,
    depth: usize,
    component_name: &str,
    emits: &[EmitDecl],
    part_styles: &PartStyleMap,
    table_ctx: Option<&TableContext>,
    text_ctx: Option<&TextStyleCtx>,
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
            format!("\"{}\"", escape_kotlin_string(value))
        }
        Some(LayoutPropValue::SlotRef(name)) | Some(LayoutPropValue::Keyword(name)) => {
            let field = to_camel_case_first_lower(name);
            validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            field
        }
        Some(LayoutPropValue::Expr(expression)) => {
            compose_collection_index_expr(expression.trim(), for_payload)
        }
        Some(LayoutPropValue::Number(number)) => format!("\"{number}\""),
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

    // The split's OWN part style (#14798). Trestle's `app-shell` sets the
    // window's background and its default text colour; before this the Box
    // was written bare, so on Compose the dark theme had a white window and
    // every unstyled label fell back to Material's black, with no drop
    // reported. The chain follows `fillMaxSize()`, as a container's follows
    // its default fill, and the part's text style is inherited by both the
    // pane and the detail, as a container's is by its children.
    let chain_indent = (depth + 2) * 4;
    let inherited_color = text_ctx.and_then(|t| t.color.as_deref());
    let style = compose_style_for_node(node, part_styles, None, chain_indent, inherited_color);
    let chain = style.as_ref().map(|s| s.modifier.clone()).unwrap_or_default();
    let child_text = match &style {
        Some(style) => Some(cell_text_style(&text_ctx.cloned().unwrap_or_default(), style)),
        None => text_ctx.cloned(),
    };
    let text_ctx = child_text.as_ref();

    let pad = "    ".repeat(depth);
    let arg_pad = "    ".repeat(depth + 1);
    let suite_pad = "    ".repeat(depth + 2);
    let modifier_pad = "    ".repeat(depth + 4);
    let pane_depth = depth + 4;
    let detail_depth = depth + 2;
    let tag = node
        .part_name
        .as_ref()
        .map(|part| format!(".testTag(\"{}\")", escape_kotlin_string(part)))
        .unwrap_or_default();

    let mut out = String::new();
    writeln!(
        out,
        "{pad}Box(modifier = Modifier.fillMaxSize(){chain}{tag}) {{"
    )
    .unwrap();
    writeln!(out, "{arg_pad}NavigationSuiteScaffoldLayout(").unwrap();
    writeln!(out, "{suite_pad}navigationSuite = {{").unwrap();
    writeln!(out, "{suite_pad}    Column(").unwrap();
    writeln!(out, "{suite_pad}        modifier = Modifier").unwrap();
    if let Some(LayoutPropValue::Number(width)) = find_prop_value(node, "pane-width") {
        writeln!(out, "{modifier_pad}.width({width}.dp)").unwrap();
    }
    writeln!(
        out,
        "{modifier_pad}.semantics {{ contentDescription = {title} }},"
    )
    .unwrap();
    writeln!(out, "{suite_pad}    ) {{").unwrap();
    out.push_str(&emit_compose_tree(
        pane,
        pane_depth,
        component_name,
        emits,
        part_styles,
        table_ctx,
        text_ctx,
        for_payload,
        None,
        false,
    )?);
    writeln!(out, "{suite_pad}    }}").unwrap();
    writeln!(out, "{suite_pad}}},").unwrap();
    if pinned {
        writeln!(
            out,
            "{suite_pad}layoutType = NavigationSuiteType.NavigationDrawer,"
        )
        .unwrap();
    }
    writeln!(out, "{arg_pad}) {{").unwrap();
    out.push_str(&emit_compose_tree(
        detail,
        detail_depth,
        component_name,
        emits,
        part_styles,
        table_ctx,
        text_ctx,
        for_payload,
        None,
        false,
    )?);
    writeln!(out, "{arg_pad}}}").unwrap();
    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

fn text_call(value_expr: &str, text_ctx: Option<&TextStyleCtx>, modifier: Option<&str>) -> String {
    text_call_aligned(value_expr, text_ctx, modifier, None)
}

/// [`text_call`] with the part's own `textAlign` (see [`text_parts_aligned`]).
fn text_call_aligned(
    value_expr: &str,
    text_ctx: Option<&TextStyleCtx>,
    modifier: Option<&str>,
    text_align: Option<&str>,
) -> String {
    let value_expr = match text_ctx.and_then(|ctx| ctx.text_transform_uppercase.as_deref()) {
        Some("false") | None => value_expr.to_string(),
        Some("true") => format!("({value_expr}).uppercase()"),
        Some(condition) => format!("if ({condition}) ({value_expr}).uppercase() else {value_expr}"),
    };
    let mut args = text_ctx.map(TextStyleCtx::text_args).unwrap_or_default();
    if let Some(align) = text_align {
        write!(args, ", textAlign = {align}").unwrap();
    }
    let modifier_arg = modifier
        .map(|value| format!(", modifier = {value}"))
        .unwrap_or_default();
    if args.is_empty() {
        format!("Text(text = {value_expr}{modifier_arg})")
    } else {
        format!("Text({value_expr}{modifier_arg}{args})")
    }
}

// Threads the full lowering context (styles, table/for scopes, inherited text
// styling) through the recursive tree walk; splitting would obscure the flow.
#[allow(clippy::too_many_arguments)]
fn emit_compose_tree(
    node: &LayoutNode,
    depth: usize,
    component_name: &str,
    emits: &[EmitDecl],
    part_styles: &PartStyleMap,
    table_ctx: Option<&TableContext>,
    // Inherited text styling for any `Text` this subtree emits; consumed
    // by `emit_text` / the inline-edit `BasicTextField`.
    text_ctx: Option<&TextStyleCtx>,
    for_payload: Option<ForPayloadScope<'_>>,
    // Threaded column-width Kotlin expression (e.g.
    // `columnWidths[_kotlinIdxc]`) for THIS node only — `Some` exactly
    // when this is a direct body child of a width-threading HostTable
    // cell `For`.  Consumed by the container emitter (merged into the
    // node's own Modifier chain).  NOT propagated to children.
    injected_width: Option<&str>,
    // Whether this node is a direct child of a Compose Row content scope.
    // Such children must be intrinsically measured unless their Mosaic
    // style explicitly asks to consume the remaining horizontal space.
    in_row_scope: bool,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    match node.tag.as_str() {
        "HostSurface" => emit_host_surface_compose(node, depth),
        "HostNavigationSplit" => emit_host_navigation_split(
            node,
            depth,
            component_name,
            emits,
            part_styles,
            table_ctx,
            text_ctx,
            for_payload,
        ),
        // UI60 (#14828): `Box` is UI29's GENERIC OPAQUE CONTAINER -- `<div>`
        // on html, `Group { }` on SwiftUI, `Item { }` on Qt -- so its children
        // lay out in flow. It lowers to Compose's `Column`.
        //
        // Until #14828 it lowered to Compose's `Box`, which layers its
        // children at a shared origin. That is `Stack`'s meaning, not `Box`'s,
        // and it made Engram's deck-stat chips draw the count ON TOP of its
        // label: `[0]` and `[Total]` both at
        // Rect.fromLTRB(49.0, 247.0, ..), eleven chips, every semantics gate
        // green throughout -- a node drawn over another node is still present,
        // still named and still "displayed".
        //
        // Compose was the only backend giving `Box` `Stack` semantics; the
        // other three were measured and already lay children out in flow, so
        // none of them changed.
        "Box" => emit_container(
            node,
            "Column",
            depth,
            component_name,
            emits,
            part_styles,
            table_ctx,
            text_ctx,
            for_payload,
            injected_width,
            in_row_scope,
        ),
        // `Stack` (UI29's `position: relative` + absolutely-positioned-children
        // container) keeps Compose's `Box`. Jetpack Compose's `Box` natively
        // layers its children (later children paint over earlier ones at the
        // same origin), so this is a close analog rather than a degradation
        // the way `HostDraggable`/`HostDropTarget` → `Column` below is. What
        // v1 doesn't yet do: turn a child's static `position: absolute` +
        // `top`/`left` into `Modifier.offset(...)`, so a Stack's children
        // currently all render at the Box's origin instead of the pixel
        // positions the web/Flutter backends place them at — the same
        // "anything else silently skipped" v1 posture `compose_box_style`
        // already documents for every other static prop it doesn't lower.
        //
        // This arm and the `Box` one above lowering to the SAME composable was
        // the #14828 bug. If they are ever merged back together, that is the
        // bug returning.
        "Stack" => emit_container(
            node,
            "Box",
            depth,
            component_name,
            emits,
            part_styles,
            table_ctx,
            text_ctx,
            for_payload,
            injected_width,
            in_row_scope,
        ),
        "Row" => emit_container(
            node,
            "Row",
            depth,
            component_name,
            emits,
            part_styles,
            table_ctx,
            text_ctx,
            for_payload,
            injected_width,
            in_row_scope,
        ),
        "HostDraggable" => emit_host_draggable(
            node,
            depth,
            component_name,
            emits,
            part_styles,
            table_ctx,
            text_ctx,
            for_payload,
            injected_width,
        ),
        "HostDropTarget" => emit_host_drop_target(
            node,
            depth,
            component_name,
            emits,
            part_styles,
            table_ctx,
            text_ctx,
            for_payload,
            injected_width,
        ),
        // UI29 §3 `HostScroll`: a scrollable viewport. Compose has no
        // scrolling container composable -- scrolling is a MODIFIER on an
        // ordinary one -- so this lowers to a `Column` whose modifier chain
        // starts with `.verticalScroll(...)`, applied in `emit_container`.
        // Routing it through the same function keeps the viewport's own part
        // styles working; a bespoke emitter would have dropped them.
        "HostScroll" => emit_container(
            node,
            "Column",
            depth,
            component_name,
            emits,
            part_styles,
            table_ctx,
            text_ctx,
            for_payload,
            injected_width,
            in_row_scope,
        ),
        "Column" => emit_container(
            node,
            "Column",
            depth,
            component_name,
            emits,
            part_styles,
            table_ctx,
            text_ctx,
            for_payload,
            injected_width,
            in_row_scope,
        ),
        // UI29 §2.1 — `HostTable` lowers to a vertical `Column`.  Before
        // walking its sections we discover the column-widths slot from a
        // nested `HostTableColGroup` (TableContext) AND the inherited
        // text style from the table's own `sheet` part, then thread both
        // down so cells get explicit widths + monospace text.
        "HostTable" => {
            let ctx = extract_table_context(node);
            let sheet_text = node
                .part_name
                .as_deref()
                .map(|p| sheet_text_style(part_styles, p))
                .unwrap_or_default();
            emit_container(
                node,
                "Column",
                depth,
                component_name,
                emits,
                part_styles,
                Some(&ctx),
                Some(&sheet_text),
                for_payload,
                injected_width,
                in_row_scope,
            )
        }
        // The structural sub-tags lower to `Column` too, preserving the
        // discovered table context + inherited text style so deeply
        // nested Rows still see them.
        "HostTableHead" | "HostTableBody" | "HostTableFoot" => {
            let section_ctx = table_ctx.map(|ctx| ctx.in_section(node.tag.as_str()));
            emit_container(
                node,
                "Column",
                depth,
                component_name,
                emits,
                part_styles,
                section_ctx.as_ref(),
                text_ctx,
                for_payload,
                injected_width,
                in_row_scope,
            )
        }
        "HostTableColGroup" => {
            // The col-group itself produces no visible Compose output —
            // column widths reach the cells via TableContext threading.
            // We still emit a `Column` so any `Col` children iterate,
            // documented as a no-op.
            emit_container(
                node,
                "Column",
                depth,
                component_name,
                emits,
                part_styles,
                table_ctx,
                text_ctx,
                for_payload,
                injected_width,
                in_row_scope,
            )
        }
        "Col" => {
            // `Col` is a column-width hint inside `HostTableColGroup`.
            // It has no Compose analog and never renders visually.
            Ok(format!(
                "{pad}// Col (column-width hint — no Compose analog)\n"
            ))
        }
        // A `Text` wears its OWN part's text style — `color`, `font-size`,
        // `font-weight`, `font-family: monospace` — layered over whatever a
        // container threaded down. Compose's `Text` inherits nothing from the
        // `Column` around it, so a style the emitter does not write onto the
        // call is simply lost. Until this arm read the part, it was: only a
        // `Text` carrying a `font-size` *prop* (#15081) looked at its part,
        // and every other label fell back to Material's default black — the
        // toolkit EmptyState's heading and DraftEditor's field labels vanished
        // into the dark theme's background, with no degradation reported.
        //
        //   part empty-state-title { color : "#f9fafb" ; }
        //   Text [ empty-state-title ] ( content : slot: title )
        //     → Text("No entries yet", …, color = Color(0xFFF9FAFB))
        //
        // With no styling in effect `text_call` keeps the labelled
        // `Text(text = …)` shape, so unstyled text lowers byte-identically.
        "Text" => {
            let inherited = text_ctx.cloned().unwrap_or_default();
            let style = compose_style_for_node(node, part_styles, None, (depth + 2) * 4, inherited.color.as_deref());
            let text = style.as_ref().map(|s| cell_text_style(&inherited, s)).unwrap_or(inherited);
            let text = if find_prop_value(node, "font-size").is_some() {
                bound_text_style(node, text)
            } else {
                text
            };
            let box_chain = style.as_ref().map(|s| s.modifier.as_str()).filter(|c| !c.is_empty());
            emit_text(node, depth, Some(&text), for_payload, part_styles, box_chain)
        },
        "Icon" => emit_icon_compose(node, depth, part_styles, text_ctx),
        "Path" => emit_path(node, depth, part_styles, for_payload),
        "Spacer" => Ok(format!("{pad}Spacer(modifier = Modifier.weight(1f))\n")),
        // `Input` is the pre-UI29 spelling retained for capabilities such as
        // multiline editing that were not present on the first HostInput
        // contract. Both spellings are native text fields on Compose.
        "HostInput" | "Input" => {
            emit_host_input(node, depth, component_name, emits, part_styles, text_ctx)
        }
        "HostButton" => emit_host_button(
            node,
            depth,
            component_name,
            emits,
            part_styles,
            text_ctx,
            for_payload,
        ),
        "HostCheckbox" => emit_host_checkbox(
            node,
            depth,
            component_name,
            emits,
            part_styles,
            text_ctx,
            for_payload,
        ),
        "HostRadio" => emit_host_radio(node, depth, component_name, emits, part_styles, text_ctx),
        "HostLink" => emit_host_link(
            node,
            depth,
            component_name,
            emits,
            part_styles,
            text_ctx,
            for_payload,
        ),
        "HostDialog" => emit_host_dialog(
            node,
            depth,
            component_name,
            emits,
            part_styles,
            table_ctx,
            text_ctx,
            for_payload,
        ),
        "HostNumberInput" => {
            emit_host_number_input(node, depth, component_name, emits, part_styles, text_ctx)
        }
        "HostSlider" => emit_host_slider(node, depth, component_name, emits, part_styles, text_ctx),
        "HostProgressRing" => emit_host_progress_ring(node, depth, part_styles),
        "HostTooltip" => emit_host_tooltip(
            node,
            depth,
            component_name,
            emits,
            part_styles,
            table_ctx,
            text_ctx,
            for_payload,
        ),
        // UI29 §3.1 / §3.2 — meta-primitives.
        "For" => emit_for_compose(
            node,
            depth,
            component_name,
            emits,
            part_styles,
            table_ctx,
            text_ctx,
            for_payload,
            /*width_thread=*/ false,
            in_row_scope,
        ),
        "If" => emit_if_compose(
            node,
            None,
            depth,
            component_name,
            emits,
            part_styles,
            table_ctx,
            text_ctx,
            for_payload,
            in_row_scope,
        ),
        // An orphan `Else` renders as a documenting Kotlin comment.
        "Else" => Ok(format!("{pad}// orphan Else — ignored\n")),
        other => Err(PipelineEmitError::UnknownPrimitive(other.to_string())),
    }
}

/// Emit a `Box` / `Row` / `Column` container.
///
/// When the node carries a `part_name` whose `.msl` part declares
/// styles (or a column width is injected), the container's `Modifier`
/// is built from [`compose_box_style`] — `.width/.height/.background/`
/// `.border/.padding` — and, for a `Box`, the `contentAlignment`
/// argument is set from `text-align`.  Otherwise the container is
/// intrinsically measured when it is a direct `Row` child and falls back
/// to the styleless `Modifier.fillMaxWidth()` shape in other scopes.
///
/// A `Row` inside a HostTable dispatches each child through
/// [`emit_table_cell`] so a child `For` in cell-position picks up the
/// threaded column width.
struct ContainerFrame {
    opener: String,
    closer: String,
    child_text: Option<TextStyleCtx>,
}

/// Lower UI35's drag source to Compose's native pointer drag modifier plus the
/// shared keyboard/screen-reader controller emitted once per component file.
#[allow(clippy::too_many_arguments)]
fn emit_host_draggable(
    node: &LayoutNode,
    depth: usize,
    component_name: &str,
    emits: &[EmitDecl],
    part_styles: &PartStyleMap,
    table_ctx: Option<&TableContext>,
    text_ctx: Option<&TextStyleCtx>,
    for_payload: Option<ForPayloadScope<'_>>,
    injected_width: Option<&str>,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let key = drag_text_prop_expr(node, "drag-key", "\"\"")?;
    let kind = drag_text_prop_expr(node, "drag-kind", "\"\"")?;
    let label = drag_text_prop_expr(node, "drag-label", &key)?;
    let disabled = drag_disabled_expr(node, "drag-disabled")?;
    let mut out = String::new();
    writeln!(out, "{pad}_mosaicDraggable(").unwrap();
    writeln!(out, "{inner}key = {key},").unwrap();
    writeln!(out, "{inner}kind = {kind},").unwrap();
    writeln!(out, "{inner}label = {label},").unwrap();
    writeln!(out, "{inner}disabled = {disabled},").unwrap();
    if let Some(dispatch) = drag_event_dispatch(
        node,
        "onDragStart",
        component_name,
        emits,
        &[("key", &key), ("kind", &kind)],
    )? {
        writeln!(out, "{inner}onDragStart = {{ {dispatch} }},").unwrap();
    }
    if let Some(dispatch) = drag_event_dispatch(
        node,
        "onDragEnd",
        component_name,
        emits,
        &[("key", &key), ("kind", &kind), ("dropped", "dropped")],
    )? {
        writeln!(out, "{inner}onDragEnd = {{ dropped -> {dispatch} }},").unwrap();
    }
    writeln!(out, "{pad}) {{").unwrap();
    out.push_str(&emit_container(
        node,
        "Column",
        depth + 1,
        component_name,
        emits,
        part_styles,
        table_ctx,
        text_ctx,
        for_payload,
        injected_width,
        false,
    )?);
    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

/// Lower UI35's target to the native Compose target modifier. Pointer and
/// keyboard paths share `_MosaicDropTargetState.accept`, preserving one event
/// payload construction path and the accepted-only `dropped` outcome.
#[allow(clippy::too_many_arguments)]
fn emit_host_drop_target(
    node: &LayoutNode,
    depth: usize,
    component_name: &str,
    emits: &[EmitDecl],
    part_styles: &PartStyleMap,
    table_ctx: Option<&TableContext>,
    text_ctx: Option<&TextStyleCtx>,
    for_payload: Option<ForPayloadScope<'_>>,
    injected_width: Option<&str>,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let target_key = drag_text_prop_expr(node, "drop-key", "\"\"")?;
    let disabled = drag_disabled_expr(node, "drop-disabled")?;
    let accepts = drag_accepts_expr(node)?.unwrap_or_else(|| "null".to_string());
    let enter_values = [("key", "data.key"), ("kind", "data.kind")];
    let drop_values = [
        ("key", "data.key"),
        ("kind", "data.kind"),
        ("targetKey", target_key.as_str()),
        ("position", "position"),
    ];

    let mut out = String::new();
    writeln!(out, "{pad}_mosaicDropTarget(").unwrap();
    writeln!(out, "{inner}targetKey = {target_key},").unwrap();
    writeln!(out, "{inner}acceptsKinds = {accepts},").unwrap();
    writeln!(out, "{inner}disabled = {disabled},").unwrap();
    for (prop, signature, values) in [
        ("onDragEnter", "data", enter_values.as_slice()),
        ("onDragLeave", "data", enter_values.as_slice()),
        ("onDropHover", "data, position", drop_values.as_slice()),
        ("onDrop", "data, position", drop_values.as_slice()),
    ] {
        if let Some(dispatch) = drag_event_dispatch(node, prop, component_name, emits, values)? {
            writeln!(out, "{inner}{prop} = {{ {signature} -> {dispatch} }},").unwrap();
        }
    }
    writeln!(out, "{pad}) {{").unwrap();
    out.push_str(&emit_container(
        node,
        "Column",
        depth + 1,
        component_name,
        emits,
        part_styles,
        table_ctx,
        text_ctx,
        for_payload,
        injected_width,
        false,
    )?);
    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

fn drag_text_prop_expr(
    node: &LayoutNode,
    name: &str,
    fallback: &str,
) -> Result<String, PipelineEmitError> {
    match find_prop_value(node, name) {
        Some(LayoutPropValue::String(value)) => Ok(format!("\"{}\"", escape_kotlin_string(value))),
        Some(LayoutPropValue::SlotRef(slot)) | Some(LayoutPropValue::Keyword(slot)) => {
            let field = to_camel_case_first_lower(slot);
            validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            Ok(format!("{field}.toString()"))
        }
        Some(LayoutPropValue::Expr(expression)) => {
            Ok(format!("({}).toString()", expression.trim()))
        }
        Some(LayoutPropValue::Number(number)) => Ok(format!("\"{number}\"")),
        Some(LayoutPropValue::EmitRef(_)) | None => Ok(fallback.to_string()),
    }
}

fn drag_disabled_expr(node: &LayoutNode, specific: &str) -> Result<String, PipelineEmitError> {
    if find_prop_value(node, specific).is_some() {
        bool_prop_expr(node, specific, "false")
    } else {
        bool_prop_expr(node, "disabled", "false")
    }
}

fn drag_accepts_expr(node: &LayoutNode) -> Result<Option<String>, PipelineEmitError> {
    let Some(value) = find_prop_value(node, "accepts") else {
        return Ok(None);
    };
    match value {
        LayoutPropValue::String(kind) => {
            Ok(Some(format!("listOf(\"{}\")", escape_kotlin_string(kind))))
        }
        LayoutPropValue::SlotRef(slot) | LayoutPropValue::Keyword(slot) => {
            let field = to_camel_case_first_lower(slot);
            validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            Ok(Some(field))
        }
        LayoutPropValue::Expr(expression) => Ok(Some(format!(
            "({}).map {{ it.toString() }}",
            expression.trim()
        ))),
        LayoutPropValue::Number(_) | LayoutPropValue::EmitRef(_) => {
            Ok(Some("emptyList()".to_string()))
        }
    }
}

fn drag_event_dispatch(
    node: &LayoutNode,
    prop: &str,
    component_name: &str,
    emits: &[EmitDecl],
    values: &[(&str, &str)],
) -> Result<Option<String>, PipelineEmitError> {
    let Some(emit_name) = find_emit_ref_prop(node, prop) else {
        return Ok(None);
    };
    let case = pascalize(&strip_on_prefix(emit_name));
    validate_safe_identifier(&case).map_err(PipelineEmitError::UnsafeEmitName)?;
    let Some(emit) = emits.iter().find(|emit| emit.name == emit_name) else {
        return Ok(Some(format!("dispatch({component_name}Event.{case})")));
    };
    if emit.params.is_empty() {
        return Ok(Some(format!("dispatch({component_name}Event.{case})")));
    }
    let args = emit
        .params
        .iter()
        .map(|param| {
            let field = to_camel_case_first_lower(&param.name);
            validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            Ok(values
                .iter()
                .find_map(|(name, value)| (*name == field).then_some(*value))
                .map(ToString::to_string)
                .unwrap_or_else(|| match &param.r#type {
                    EmitPayloadType::Text | EmitPayloadType::Color => "\"\"".to_string(),
                    EmitPayloadType::Number => "0.0".to_string(),
                    EmitPayloadType::Bool => "false".to_string(),
                    EmitPayloadType::Component(_) => "TODO()".to_string(),
                }))
        })
        .collect::<Result<Vec<_>, PipelineEmitError>>()?;
    Ok(Some(format!(
        "dispatch({component_name}Event.{case}({}))",
        args.join(", ")
    )))
}

/// The context a container frame is written against.
///
/// Grouped when UI73's wheel modifier became an eighth argument and tripped
/// clippy's limit; the four are all "what surrounds this node" rather than
/// what it is.
struct FrameCtx<'a> {
    table: Option<&'a TableContext>,
    text: Option<&'a TextStyleCtx>,
    injected_width: Option<&'a str>,
    /// Precomputed by the caller: this writer has no `emits` or component
    /// name, and the wheel handler needs both to build its dispatch (UI73).
    wheel_modifier: Option<&'a str>,
}

fn emit_container_frame(
    node: &LayoutNode,
    composable: &str,
    depth: usize,
    part_styles: &PartStyleMap,
    frame_ctx: &FrameCtx<'_>,
) -> ContainerFrame {
    let FrameCtx {
        table: table_ctx,
        text: text_ctx,
        injected_width,
        wheel_modifier,
    } = *frame_ctx;
    let pad = "    ".repeat(depth);
    let composable = wrap_row_composable(node, part_styles, flow_wrapped_composable(node, part_styles, composable));
    let mut opener = String::new();
    let chain_indent = (depth + 2) * 4;
    let inherited_color = text_ctx.and_then(|t| t.color.as_deref());
    let style: Option<ComposeStyle> = if let Some(part) = &node.part_name {
        let base_props = part_styles.get(part).map(|v| v.as_slice()).unwrap_or(&[]);
        let state_layers = collect_state_layers(node, part, part_styles);
        if !base_props.is_empty() || !state_layers.is_empty() || injected_width.is_some() {
            Some(compose_box_style(
                base_props,
                &state_layers,
                injected_width,
                chain_indent,
                inherited_color,
            ))
        } else {
            None
        }
    } else if injected_width.is_some() {
        Some(compose_box_style(
            &[],
            &[],
            injected_width,
            chain_indent,
            inherited_color,
        ))
    } else {
        None
    };

    // UI29 §3 — a split `HostScroll` reaches this path instead of
    // `emit_container`, and must still scroll.
    let mut style = style;
    if let Some(prefix) = host_scroll_modifier_prefix(node, chain_indent) {
        match &mut style {
            Some(style) => style.modifier.insert_str(0, &prefix),
            None => {
                style = Some(ComposeStyle {
                    modifier: prefix,
                    background: None,
                    justify_content: None,
                    align_items: None,
                    content_alignment: None,
                    text_color: None,
                    font_family_mono: false,
                    font_size: None,
                    letter_spacing: None,
                    text_transform_uppercase: None,
                    dropped: Vec::new(),
                    gap: None,
                    font_weight: None,
                })
            }
        }
    }

    let has_style_chain = style
        .as_ref()
        .map(|s| !s.modifier.is_empty())
        .unwrap_or(false);
    let semantic_modifier = table_semantics_modifier(node, table_ctx);
    let focus_modifier = table_focus_modifier(node, table_ctx);
    let radio_group_modifier: Option<String> = if container_needs_radio_group_semantics(node) {
        Some("selectableGroup()".to_string())
    } else {
        None
    };
    let has_chain =
        has_style_chain
        || semantic_modifier.is_some()
        || focus_modifier.is_some()
        || wheel_modifier.is_some()
        || radio_group_modifier.is_some();
    let content_alignment = style.as_ref().and_then(|s| s.content_alignment.clone());
    let gap = style.as_ref().and_then(|s| s.gap.clone());
    let justify_content = style.as_ref().and_then(|s| s.justify_content.clone());
    let align_items = style.as_ref().and_then(|s| s.align_items.clone());
    let child_text: Option<TextStyleCtx> = match &style {
        Some(s) => {
            let inherited = text_ctx.cloned().unwrap_or_default();
            Some(cell_text_style(&inherited, s))
        }
        None => text_ctx.cloned(),
    };
    let child_text = if node.tag == "HostTable" {
        Some(bound_text_style(node, child_text.unwrap_or_default()))
    } else { child_text };

    if has_chain || content_alignment.is_some() || gap.is_some() {
        let modifier_pad = "    ".repeat(depth + 1);
        writeln!(opener, "{pad}{composable}(").unwrap();
        if has_style_chain {
            let chain = style.as_ref().map(|s| s.modifier.as_str()).unwrap_or("");
            // `fillMaxWidth()` is this emitter's DEFAULT width for a
            // container, not an alternative to styling it. Writing the two as
            // an either/or meant authoring any unrelated property -- a
            // background, a border, a padding -- silently cancelled the
            // default and let the container shrink to its content (#14795).
            //
            // It goes FIRST so an explicit `width`/`fillMaxWidth` later in the
            // chain still wins: Compose resolves size modifiers in order.
            if chain_sets_own_width(chain) {
                write!(opener, "{modifier_pad}modifier = Modifier{chain}").unwrap();
            } else {
                let fill = container_default_fill(node, part_styles);
                write!(opener, "{modifier_pad}modifier = Modifier.{fill}{chain}").unwrap();
            }
        } else {
            let fill = container_default_fill(node, part_styles);
            write!(opener, "{modifier_pad}modifier = Modifier.{fill}").unwrap();
        }
        if let Some(semantics) = &semantic_modifier {
            write!(opener, "\n{}.{semantics}", " ".repeat(chain_indent)).unwrap();
        }
        if let Some(focus) = &focus_modifier {
            write!(opener, "\n{}.{focus}", " ".repeat(chain_indent)).unwrap();
        }
        if let Some(wheel) = wheel_modifier {
            write!(opener, "\n{}.{wheel}", " ".repeat(chain_indent)).unwrap();
        }
        if let Some(semantics) = &radio_group_modifier {
            write!(opener, "\n{}.{semantics}", " ".repeat(chain_indent)).unwrap();
        }
        writeln!(opener, ",").unwrap();
        for argument in
            container_arrangement_arguments(
                composable,
                content_alignment.as_deref(),
                gap.as_deref(),
                justify_content.as_deref(),
                align_items.as_deref(),
            )
        {
            writeln!(opener, "{modifier_pad}{argument},").unwrap();
        }
        if node.children.is_empty() {
            writeln!(opener, "{pad}) {{ }}").unwrap();
            return ContainerFrame {
                opener,
                closer: String::new(),
                child_text,
            };
        }
        writeln!(opener, "{pad}) {{").unwrap();
    } else if node.children.is_empty() {
        let fill = container_default_fill(node, part_styles);
        writeln!(opener, "{pad}{composable}(modifier = Modifier.{fill}) {{ }}").unwrap();
        return ContainerFrame {
            opener,
            closer: String::new(),
            child_text,
        };
    } else {
        let fill = container_default_fill(node, part_styles);
        writeln!(opener, "{pad}{composable}(modifier = Modifier.{fill}) {{").unwrap();
    }

    ContainerFrame {
        opener,
        closer: format!("{pad}}}\n"),
        child_text,
    }
}

/// A `HostRadio` child's literal `group: "..."` value, if authored.
///
/// Only a literal `String` is synthesizable into a shared container-
/// level a11y grouping (`#13007`) — a `slot:`-bound group can't be
/// bucketed into a fixed set of containers at compile time, so those
/// radios are left exactly as before (ungrouped, matching the
/// pre-#13007 behavior for every `LayoutPropValue` shape).
fn host_radio_literal_group_key(node: &LayoutNode) -> Option<&str> {
    if node.tag != "HostRadio" {
        return None;
    }
    match find_prop_value(node, "group") {
        Some(LayoutPropValue::String(s)) => Some(s.as_str()),
        _ => None,
    }
}

/// Whether a container's direct children include 2+ `HostRadio` nodes
/// sharing the same literal `group:` value (`#13007`). Compose Material
/// has no dedicated "RadioGroup" composable — mutual-exclusion grouping
/// is purely the `Modifier.selectableGroup()` a11y convention layered
/// onto whichever container physically holds the options, so this is
/// additive: it changes nothing about how each `RadioButton`'s own
/// `selected`/`onClick` is computed (still entirely local to its own
/// `checked`/`onSelect` props), only the ancestor's semantics.
fn container_needs_radio_group_semantics(node: &LayoutNode) -> bool {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for child in &node.children {
        if let Some(key) = host_radio_literal_group_key(child) {
            *counts.entry(key).or_insert(0) += 1;
        }
    }
    counts.values().any(|&count| count >= 2)
}

/// Whether ANY container anywhere in the layout needs
/// `.selectableGroup()` (`#13007`) — gates the one-time
/// `androidx.compose.foundation.selection.selectableGroup` import.
fn layout_has_radio_group(node: &LayoutNode) -> bool {
    container_needs_radio_group_semantics(node) || node.children.iter().any(layout_has_radio_group)
}

/// The set of literal `group:` values that get real
/// `.selectableGroup()` semantics anywhere in this component
/// (`#13007`) — i.e. every key with 2+ direct-sibling members under
/// some container, per [`container_needs_radio_group_semantics`].
/// Package capability analysis calls this so strict-profile reporting
/// cannot drift from `emit_container`'s actual lowering.
pub fn radio_groups_with_native_semantics(root: &LayoutNode) -> HashSet<String> {
    let mut result = HashSet::new();
    collect_grouped_radio_keys(root, &mut result);
    result
}

/// Resolve a Mosaic Row child's request to consume remaining horizontal room.
///
/// CSS-authored components commonly use either `flex-grow: N` or
/// `width: 100%`. Compose Rows do not shrink a preceding `fillMaxWidth()`
/// child the way CSS flexbox does, so both idioms lower to RowScope `weight`.
/// Invalid, non-finite, zero, and negative grow values stay intrinsic.
fn compose_row_weight(props: &[StyleProp]) -> Option<String> {
    if let Some(value) = props
        .iter()
        .find(|prop| prop.name == "flex-grow")
        .and_then(|prop| flex_grow_weight(&prop.value))
    {
        return Some(value);
    }
    // A percentage in a Row is a SHARE of it: seven `14.2857%` day names
    // split the Row seven ways, and `100%` takes what is left (weight 1, as
    // before). `weight` divides the remaining space by the ratios, so equal
    // percentages come out equal whatever they sum to.
    percent_width_fraction(props).map(kotlin_fraction)
}

fn collect_grouped_radio_keys(node: &LayoutNode, out: &mut HashSet<String>) {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for child in &node.children {
        if let Some(key) = host_radio_literal_group_key(child) {
            *counts.entry(key).or_insert(0) += 1;
        }
    }
    for (key, count) in &counts {
        if *count >= 2 {
            out.insert(key.to_string());
        }
    }
    for child in &node.children {
        collect_grouped_radio_keys(child, out);
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_container(
    node: &LayoutNode,
    composable: &str,
    depth: usize,
    component_name: &str,
    emits: &[EmitDecl],
    part_styles: &PartStyleMap,
    table_ctx: Option<&TableContext>,
    text_ctx: Option<&TextStyleCtx>,
    for_payload: Option<ForPayloadScope<'_>>,
    injected_width: Option<&str>,
    in_row_scope: bool,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let composable = wrap_row_composable(node, part_styles, flow_wrapped_composable(node, part_styles, composable));
    let mut out = String::new();

    // Build the part-style chain for this node (if any).  The chain
    // lines are indented one level deeper than the `Box(` opener so the
    // multi-line `modifier = Modifier\n    .width(...)` reads cleanly.
    let chain_indent = (depth + 2) * 4;
    // The inherited sheet text color (if any) becomes the foreground
    // fall-back arm of a cell's `color` `if/else`, so a `state selected`
    // override doesn't blow away the sheet's base color in the
    // not-selected case.
    let inherited_color = text_ctx.and_then(|t| t.color.as_deref());
    let mut style: Option<ComposeStyle> = if let Some(part) = &node.part_name {
        let base_props = part_styles.get(part).map(|v| v.as_slice()).unwrap_or(&[]);
        let state_layers = collect_state_layers(node, part, part_styles);
        if !base_props.is_empty() || !state_layers.is_empty() || injected_width.is_some() {
            Some(compose_box_style(
                base_props,
                &state_layers,
                injected_width,
                chain_indent,
                inherited_color,
            ))
        } else {
            None
        }
    } else if injected_width.is_some() {
        // Width injected onto a part-less node — still emit the frame.
        Some(compose_box_style(
            &[],
            &[],
            injected_width,
            chain_indent,
            inherited_color,
        ))
    } else {
        None
    };

    // UI29 §3 `HostScroll` — scrolling is a modifier in Compose, not a
    // container, so it is prefixed onto whatever chain the part already has.
    // First in the chain deliberately: the viewport must be able to scroll
    // its content before padding or size constraints are applied to it.
    if let Some(prefix) = host_scroll_modifier_prefix(node, chain_indent) {
        if let Some(style) = &mut style {
            style.modifier.insert_str(0, &prefix);
        } else {
            style = Some(ComposeStyle {
                modifier: prefix,
                background: None,
                justify_content: None,
                align_items: None,
                content_alignment: None,
                text_color: None,
                font_family_mono: false,
                font_size: None,
                letter_spacing: None,
                text_transform_uppercase: None,
                dropped: Vec::new(),
                gap: None,
                font_weight: None,
            });
        }
    }

    // A direct Row child participates in RowScope measurement. Mosaic's
    // `flex-grow` and percentage-width idioms both mean "take the remaining
    // horizontal space" here; Compose expresses that as `weight`. Every
    // other Row child stays intrinsic so it cannot starve later siblings.
    if in_row_scope {
        let row_props = node
            .part_name
            .as_deref()
            .and_then(|part| part_styles.get(part));
        let weight = row_props.and_then(|props| compose_row_weight(props));
        // UI59 -- `flex-shrink: 0` means "do not squeeze me".
        //
        // The comment above says every other Row child "stays intrinsic so
        // it cannot starve later siblings". Measured, that is not what
        // happens: a plain Row child beside a long Text measures 0 x 112 --
        // Compose hands the remaining width to each child in order and the
        // last one gets nothing. `wrapContentWidth(unbounded = true)` is
        // what actually holds the width; the same probe measured
        // `IntrinsicSize.Min` and `IntrinsicSize.Max` and BOTH still
        // starved at 0, so this is not the modifier reasoning would pick.
        //
        // A weighted child is asking to absorb slack, which is the
        // opposite request, so `flex-grow` wins and the shrink guard is
        // skipped rather than both being emitted.
        // UI59 §4 -- a Row child is not starved.
        //
        // CSS gives every flex item `min-width: auto`: it shrinks toward
        // its content and then stops, and the container overflows. Compose
        // has no such floor -- it hands out the remaining width in order
        // and the last child gets whatever is left, which can be nothing.
        // So the floor is applied here, to every child that is not already
        // asking to absorb slack.
        //
        // `flex-grow` IS that opposite request, so a weighted child keeps
        // its weight and no floor.
        let holds_width = weight.is_none();
        if let Some(weight) = weight {
            let cpad = " ".repeat(chain_indent);
            let prefix = format!("\n{cpad}.weight({weight}f)");
            if let Some(style) = &mut style {
                style.modifier.insert_str(0, &prefix);
            } else {
                style = Some(ComposeStyle {
                    modifier: prefix,
                    background: None,
                    justify_content: None,
                    align_items: None,
                    content_alignment: None,
                    text_color: None,
                    font_family_mono: false,
                    font_size: None,
                    letter_spacing: None,
                    text_transform_uppercase: None,
                    dropped: Vec::new(),
                    gap: None,
                    font_weight: None,
                });
            }
        }
        if holds_width {
            let cpad = " ".repeat(chain_indent);
            let prefix = format!("\n{cpad}.wrapContentWidth(unbounded = true)");
            if let Some(style) = &mut style {
                style.modifier.insert_str(0, &prefix);
            } else {
                style = Some(ComposeStyle {
                    modifier: prefix,
                    background: None,
                    justify_content: None,
                    align_items: None,
                    content_alignment: None,
                    text_color: None,
                    font_family_mono: false,
                    font_size: None,
                    letter_spacing: None,
                    text_transform_uppercase: None,
                    dropped: Vec::new(),
                    gap: None,
                    font_weight: None,
                });
            }
        }
    }

    let has_style_chain = style
        .as_ref()
        .map(|s| !s.modifier.is_empty())
        .unwrap_or(false);
    let semantic_modifier = table_semantics_modifier(node, table_ctx);
    let focus_modifier = table_focus_modifier(node, table_ctx);
    let wheel_modifier = table_wheel_modifier(node, table_ctx, component_name);
    // The accumulator has to survive between scroll events, and a Modifier
    // cannot hold state, so this is a line before the composable rather
    // than another chain segment (UI73).
    if let Some(prelude) = table_wheel_state_prelude(node, table_ctx) {
        writeln!(out, "{pad}{prelude}").unwrap();
    }
    // #13007: a container physically holding 2+ same-group HostRadio
    // siblings gets `.selectableGroup()` for native mutual-exclusion
    // a11y semantics — purely additive, doesn't touch each radio's own
    // selected/onClick wiring.
    let radio_group_modifier: Option<String> = if container_needs_radio_group_semantics(node) {
        Some("selectableGroup()".to_string())
    } else {
        None
    };
    let has_chain =
        has_style_chain
        || semantic_modifier.is_some()
        || focus_modifier.is_some()
        || wheel_modifier.is_some()
        || radio_group_modifier.is_some();
    let content_alignment = style.as_ref().and_then(|s| s.content_alignment.clone());
    let gap = style.as_ref().and_then(|s| s.gap.clone());
    let justify_content = style.as_ref().and_then(|s| s.justify_content.clone());
    let align_items = style.as_ref().and_then(|s| s.align_items.clone());

    // The text style children inherit: a styled Box may override the
    // inherited (sheet) color / font for its own cell text.
    let child_text: Option<TextStyleCtx> = match &style {
        Some(s) => {
            let inherited = text_ctx.cloned().unwrap_or_default();
            Some(cell_text_style(&inherited, s))
        }
        None => text_ctx.cloned(),
    };
    let child_text = if node.tag == "HostTable" {
        Some(bound_text_style(node, child_text.unwrap_or_default()))
    } else { child_text };

    // ---- opener -----------------------------------------------------
    if has_chain || content_alignment.is_some() || gap.is_some() {
        // Multi-line styled opener.
        let modifier_pad = "    ".repeat(depth + 1);
        writeln!(out, "{pad}{composable}(").unwrap();
        if has_style_chain {
            let chain = style.as_ref().map(|s| s.modifier.as_str()).unwrap_or("");
            // Same defaulting as `emit_container` (#14795). Keeping the two
            // paths in step matters: a container only takes THIS one once its
            // section grows large enough to be split, so fixing one alone
            // would hold until a layout grew and then quietly stop -- exactly
            // how the HostScroll modifier behaved in #14736.
            if in_row_scope || chain_sets_own_width(chain) {
                write!(out, "{modifier_pad}modifier = Modifier{chain}").unwrap();
            } else {
                let fill = container_default_fill(node, part_styles);
                write!(out, "{modifier_pad}modifier = Modifier.{fill}{chain}").unwrap();
            }
        } else {
            let modifier = if in_row_scope {
                "Modifier".to_string()
            } else {
                format!("Modifier.{}", container_default_fill(node, part_styles))
            };
            write!(out, "{modifier_pad}modifier = {modifier}").unwrap();
        }
        if let Some(semantics) = &semantic_modifier {
            write!(out, "\n{}.{semantics}", " ".repeat(chain_indent)).unwrap();
        }
        if let Some(focus) = &focus_modifier {
            write!(out, "\n{}.{focus}", " ".repeat(chain_indent)).unwrap();
        }
        if let Some(wheel) = &wheel_modifier {
            write!(out, "\n{}.{wheel}", " ".repeat(chain_indent)).unwrap();
        }
        if let Some(semantics) = &radio_group_modifier {
            write!(out, "\n{}.{semantics}", " ".repeat(chain_indent)).unwrap();
        }
        writeln!(out, ",").unwrap();
        for argument in
            container_arrangement_arguments(
                composable,
                content_alignment.as_deref(),
                gap.as_deref(),
                justify_content.as_deref(),
                align_items.as_deref(),
            )
        {
            writeln!(out, "{modifier_pad}{argument},").unwrap();
        }
        if node.children.is_empty() {
            writeln!(out, "{pad}) {{ }}").unwrap();
            return Ok(out);
        }
        writeln!(out, "{pad}) {{").unwrap();
    } else {
        // A Row child is intrinsic unless its style produced a weight/size.
        // Outside RowScope, retain the v0.1.0 fill-width fallback.
        let modifier = if in_row_scope {
            "Modifier".to_string()
        } else {
            format!("Modifier.{}", container_default_fill(node, part_styles))
        };
        if node.children.is_empty() {
            writeln!(out, "{pad}{composable}(modifier = {modifier}) {{ }}").unwrap();
            return Ok(out);
        }
        writeln!(out, "{pad}{composable}(modifier = {modifier}) {{").unwrap();
    }

    // ---- body -------------------------------------------------------
    // A `Row` inside a HostTable routes each child through
    // `emit_table_cell` so cell-position `For`s get width threading.
    if composable == "Row" && table_ctx.is_some() {
        for (position, cell) in node.children.iter().enumerate() {
            out.push_str(&emit_table_cell(
                cell,
                depth + 1,
                component_name,
                emits,
                part_styles,
                table_ctx,
                child_text.as_ref(),
                for_payload,
                position == 0,
            )?);
        }
    } else {
        out.push_str(&emit_children_compose(
            &node.children,
            depth + 1,
            component_name,
            emits,
            part_styles,
            table_ctx,
            child_text.as_ref(),
            for_payload,
            None,
            composable == "Row",
        )?);
    }
    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

/// Emit a single cell of a `Row` inside a `HostTable`.  When the cell is
/// a `For` with both an `index:` binding AND a live `column_widths_slot`,
/// route through [`emit_for_compose`]'s width-threading mode so each
/// iteration's `Box` picks up `.width(columnWidths[_kotlinIdx<idx>].dp)`.
/// Anything else falls through to the normal walker.
#[allow(clippy::too_many_arguments)]
fn emit_table_cell(
    cell: &LayoutNode,
    depth: usize,
    component_name: &str,
    emits: &[EmitDecl],
    part_styles: &PartStyleMap,
    table_ctx: Option<&TableContext>,
    text_ctx: Option<&TextStyleCtx>,
    for_payload: Option<ForPayloadScope<'_>>,
    // Whether this is the row's FIRST cell, in a table whose rows open with a
    // fixed one (#14843). Positional because the colgroup is: the leading cell
    // has no name distinguishing it from any other.
    is_leading: bool,
) -> Result<String, PipelineEmitError> {
    let leading_ctx;
    let table_ctx = match table_ctx {
        Some(ctx)
            if is_leading
                && ctx
                    .native_semantics
                    .as_ref()
                    .is_some_and(|s| s.leading_cell) =>
        {
            leading_ctx = TableContext {
                semantic_scope: TableSemanticScope::LeadingCell {
                    row_index: match &ctx.semantic_scope {
                        TableSemanticScope::BodyRow { row_index } => Some(row_index.clone()),
                        _ => None,
                    },
                },
                ..ctx.clone()
            };
            Some(&leading_ctx)
        }
        other => other,
    };
    if let Some(ctx) = table_ctx {
        if ctx.column_widths_slot.is_some()
            && cell.tag == "For"
            && find_keyword_prop(cell, "index").is_some()
        {
            return emit_for_compose(
                cell,
                depth,
                component_name,
                emits,
                part_styles,
                table_ctx,
                text_ctx,
                for_payload,
                /*width_thread=*/ true,
                true,
            );
        }
    }
    emit_compose_tree(
        cell,
        depth,
        component_name,
        emits,
        part_styles,
        table_ctx,
        text_ctx,
        for_payload,
        None,
        true,
    )
}

/// Walk a list of sibling children with explicit If/Else pairing
/// (mirrors the equivalent helpers in `mosaic-emit-html` and
/// `mosaic-emit-swiftui`).  When the walker sees an `If`, it peeks
/// the next sibling; if it's `Else`, both branches are handed to
/// [`emit_if_compose`] together and the walker advances past both.
/// All other nodes flow through [`emit_compose_tree`] unchanged.
#[allow(clippy::too_many_arguments)]
fn emit_children_compose(
    children: &[LayoutNode],
    depth: usize,
    component_name: &str,
    emits: &[EmitDecl],
    part_styles: &PartStyleMap,
    table_ctx: Option<&TableContext>,
    text_ctx: Option<&TextStyleCtx>,
    for_payload: Option<ForPayloadScope<'_>>,
    // Threaded column-width expression to inject into each DIRECT plain
    // child's Modifier chain.  `Some` only on the body-children dispatch
    // of a width-threading HostTable cell `For`.
    injected_width: Option<&str>,
    in_row_scope: bool,
) -> Result<String, PipelineEmitError> {
    let mut out = String::new();
    let mut i = 0;
    while i < children.len() {
        let child = &children[i];
        if child.tag == "If" {
            let else_node = children.get(i + 1).filter(|n| n.tag == "Else");
            out.push_str(&emit_if_compose(
                child,
                else_node,
                depth,
                component_name,
                emits,
                part_styles,
                table_ctx,
                text_ctx,
                for_payload,
                in_row_scope,
            )?);
            i += if else_node.is_some() { 2 } else { 1 };
            continue;
        }
        out.push_str(&emit_compose_tree(
            child,
            depth,
            component_name,
            emits,
            part_styles,
            table_ctx,
            text_ctx,
            for_payload,
            injected_width,
            in_row_scope,
        )?);
        i += 1;
    }
    Ok(out)
}

/// Lower a `For ( each: <coll>, as: <name>, index: <name>? )` to a
/// Kotlin `forEachIndexed { idx, item -> ... }` (when `index:` is
/// present) or `forEach { item -> ... }` (when it isn't).
///
/// Compose's preferred iteration shape is plain Kotlin collection
/// extensions inside a layout container — `Column { rows.forEach { … } }`
/// composes naturally because the trailing lambda is a `@Composable`
/// content block.  The `forEachIndexed` form drops the `Int` index
/// directly into scope; moslayout's `index:` binding is a number-
/// typed slot in the runtime's expression-language scope, and Kotlin
/// accepts `Int == Double` via its `Number` coercion in `==` calls,
/// so verbatim Expr text like `( r == editRow && c == editCol )`
/// compiles without further widening.
#[allow(clippy::too_many_arguments)]
fn emit_for_compose(
    node: &LayoutNode,
    depth: usize,
    component_name: &str,
    emits: &[EmitDecl],
    part_styles: &PartStyleMap,
    table_ctx: Option<&TableContext>,
    text_ctx: Option<&TextStyleCtx>,
    for_payload: Option<ForPayloadScope<'_>>,
    // When true AND a `column_widths_slot` is live AND this For has an
    // `index:` binding, each iteration's body Box gets a threaded
    // `.width(<slot>[_kotlinIdx<idx>].dp)`.  See [`emit_table_cell`].
    width_thread: bool,
    in_row_scope: bool,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner_depth = depth + 1;

    let coll = match node.props.iter().find(|p| p.name == "each") {
        Some(p) => match &p.value {
            LayoutPropValue::SlotRef(s) => to_camel_case_first_lower(s),
            LayoutPropValue::Expr(text) => text.trim().to_string(),
            // UI29 §3.4 — a bare `Keyword` names an enclosing For's
            // `as:` binding (nested For over the outer's element).
            LayoutPropValue::Keyword(name) => to_camel_case_first_lower(name),
            _ => "emptyList<Any>()".to_string(),
        },
        None => "emptyList<Any>()".to_string(),
    };

    let as_name = find_keyword_prop(node, "as")
        .as_deref()
        .map(to_camel_case_first_lower)
        .unwrap_or_else(|| "item".to_string());
    let index_name = find_keyword_prop(node, "index")
        .as_deref()
        .map(to_camel_case_first_lower);

    let header = match &index_name {
        Some(idx) => {
            // The closure parameter binds the offset as an `Int`
            // under a `_kotlinIdx<idx>` shadow name, and we
            // immediately re-bind `<idx>` to a `Double` so the
            // moslayout author's verbatim expression text (e.g.
            // `( r == editRow && c == editCol )`) compiles cleanly
            // against `number`-typed slots that lower to `Double`.
            //
            // Kotlin's `==` operator does NOT allow `Int == Double`
            // (it desugars to a strict-type `.equals` call), so
            // without this cast the visicalc Grid's per-cell
            // `is-editing` predicate would fail to compile.
            //
            // The moslayout NAME grammar
            // `[a-zA-Z][a-zA-Z0-9]*(-...)*` can never produce a
            // leading underscore, so `_kotlinIdx<idx>` is
            // collision-free against any author-supplied name.  The
            // pattern mirrors `mosaic-emit-swiftui`'s
            // `_swiftIdx<idx>` rename for the same reason.
            let inner_pad = "    ".repeat(inner_depth);
            format!(
                "{pad}{coll}.forEachIndexed {{ _kotlinIdx{idx}, {as_name} ->\n\
                 {inner_pad}val {idx}: Double = _kotlinIdx{idx}.toDouble()\n",
                coll = coll,
                idx = idx,
                as_name = as_name,
            )
        }
        None => format!(
            "{pad}{coll}.forEach {{ {as_name} ->\n",
            coll = coll,
            as_name = as_name,
        ),
    };

    // HostTable column-width threading.  When this For sits in
    // cell-position inside a HostTable Row AND the TableContext carries a
    // `column_widths_slot` AND we have an `index:` binding, each
    // iteration's cell Box takes an explicit width
    // `columnWidths[_kotlinIdx<idx>].dp` rather than auto-sizing.  We
    // index with the `_kotlinIdx<idx>` Int SHADOW (not `<idx>`, which is
    // re-bound to a `Double` for the predicates and cannot index a
    // Kotlin `List`).  The width threads into the body child's Modifier
    // chain (via `injected_width`) so it lands BEFORE background/border.
    let width_expr: Option<String> = if width_thread {
        match (
            &index_name,
            table_ctx.and_then(|c| c.column_widths_slot.as_deref()),
        ) {
            (Some(idx), Some(slot)) => Some(format!("{slot}[_kotlinIdx{idx}]")),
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
    let scoped_table_ctx = table_ctx.map(|ctx| ctx.in_loop(index_name.as_deref()));

    let mut out = header;
    if node.children.is_empty() {
        // Compose's content lambda is fine with no children — the
        // forEach loop just runs zero times' worth of layout.  Still
        // we emit a comment so the generated body is greppable.
        out.push_str(&format!(
            "{}// (empty For body)\n",
            "    ".repeat(inner_depth)
        ));
    } else {
        out.push_str(&emit_children_compose(
            &node.children,
            inner_depth,
            component_name,
            emits,
            part_styles,
            scoped_table_ctx.as_ref(),
            text_ctx,
            scoped_payload,
            width_expr.as_deref(),
            in_row_scope,
        )?);
    }
    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

/// Lower an `If ( when: <expr> ) { ... } Else { ... }` pair to a
/// Kotlin `if (cond) { ... } else { ... }` block.  The condition is
/// the `when:` prop's expression text verbatim (moslayout's
/// expression grammar is a strict subset of Kotlin's so identifiers,
/// member access, indexing, `==`, `!=`, `<`, `<=`, `>`, `>=`, `&&`,
/// `||`, `!` all carry across unchanged).  Literal `when: true` /
/// `when: false` fold at compile time so the generated file omits
/// the dead branch entirely.
///
/// The `else_node` parameter is `None` when the parent walker found
/// no sibling `Else` after the `If`.  In that case we emit just the
/// then-branch — Compose accepts a bare `if (cond) { … }` inside a
/// layout block because the trailing-else type is `Unit?`.
///
/// **Each branch runs inside `_MosaicBranch { … }`**, a non-inline
/// composable, so its body compiles to a lambda method of its own. A
/// plain `if` keeps both branches in the enclosing lambda's bytecode, so an
/// app shell's view chain (`If a { } Else { If b { } Else { … } }`) piled
/// every view into one JVM method. Trestle's seventh view (Checklists, C3a
/// of #14018) pushed it past the JVM's 64 KB limit:
/// `MethodTooLargeException: TaskAppKt.TaskApp$lambda$1$0$1`. The branch
/// still lays out in its parent: `_MosaicBranch` adds no layout node, and a
/// Row or Column scope stays an implicit receiver inside the lambda.
#[allow(clippy::too_many_arguments)]
fn emit_if_compose(
    node: &LayoutNode,
    else_node: Option<&LayoutNode>,
    depth: usize,
    component_name: &str,
    emits: &[EmitDecl],
    part_styles: &PartStyleMap,
    table_ctx: Option<&TableContext>,
    text_ctx: Option<&TextStyleCtx>,
    for_payload: Option<ForPayloadScope<'_>>,
    in_row_scope: bool,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner_depth = depth + 1;

    let when = find_prop_value(node, "when");

    // Compile-time fold for `when: true` / `when: false`.
    if let Some(LayoutPropValue::Keyword(k)) = when {
        match k.as_str() {
            "true" => {
                return emit_children_compose(
                    &node.children,
                    depth,
                    component_name,
                    emits,
                    part_styles,
                    table_ctx,
                    text_ctx,
                    for_payload,
                    None,
                    in_row_scope,
                );
            }
            "false" => {
                if let Some(e) = else_node {
                    return emit_children_compose(
                        &e.children,
                        depth,
                        component_name,
                        emits,
                        part_styles,
                        table_ctx,
                        text_ctx,
                        for_payload,
                        None,
                        in_row_scope,
                    );
                }
                return Ok(String::new());
            }
            _ => {}
        }
    }

    let cond_expr = match when {
        Some(LayoutPropValue::SlotRef(s)) => {
            format!("_mosaicTruthy({})", to_camel_case_first_lower(s))
        }
        Some(LayoutPropValue::Expr(e)) => format!("_mosaicTruthy({})", e.trim()),
        Some(LayoutPropValue::Keyword(k)) => {
            format!("_mosaicTruthy({})", to_camel_case_first_lower(k))
        }
        Some(LayoutPropValue::String(s)) => format!("_mosaicTruthy(\"{s}\")"),
        Some(LayoutPropValue::Number(n)) => format!("_mosaicTruthy({n})"),
        Some(LayoutPropValue::EmitRef(name)) => format!("_mosaicTruthy({name})"),
        None => "false".to_string(),
    };

    let branch_pad = "    ".repeat(inner_depth);
    let mut out = String::new();
    writeln!(out, "{pad}if ({cond_expr}) {{").unwrap();
    writeln!(out, "{branch_pad}_MosaicBranch {{").unwrap();
    out.push_str(&emit_children_compose(
        &node.children,
        inner_depth + 1,
        component_name,
        emits,
        part_styles,
        table_ctx,
        text_ctx,
        for_payload,
        None,
        in_row_scope,
    )?);
    writeln!(out, "{branch_pad}}}").unwrap();
    if let Some(e) = else_node {
        writeln!(out, "{pad}}} else {{").unwrap();
        writeln!(out, "{branch_pad}_MosaicBranch {{").unwrap();
        out.push_str(&emit_children_compose(
            &e.children,
            inner_depth + 1,
            component_name,
            emits,
            part_styles,
            table_ctx,
            text_ctx,
            for_payload,
            None,
            in_row_scope,
        )?);
        writeln!(out, "{branch_pad}}}").unwrap();
    }
    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

/// Find a prop whose value is a `Keyword` and return its NAME text.
/// Used by `emit_for_compose` for the `as:` / `index:` props.
fn find_keyword_prop(node: &LayoutNode, prop_name: &str) -> Option<String> {
    node.props.iter().find_map(|p| {
        if p.name == prop_name {
            if let LayoutPropValue::Keyword(s) = &p.value {
                return Some(s.clone());
            }
        }
        None
    })
}

fn emit_icon_compose(
    node: &LayoutNode,
    depth: usize,
    part_styles: &PartStyleMap,
    text_ctx: Option<&TextStyleCtx>,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let chain_indent = (depth + 2) * 4;
    let inherited_color = text_ctx.and_then(|text| text.color.as_deref());
    let style = compose_style_for_node(node, part_styles, None, chain_indent, inherited_color);

    let glyph = match text_prop_expr(node, "glyph")? {
        Some(value) => value,
        None => match text_prop_expr(node, "source")? {
            Some(value) => value,
            None => text_prop_expr(node, "name")?.unwrap_or_else(|| "\"star\"".to_string()),
        },
    };
    let description = match text_prop_expr(node, "aria-label")? {
        Some(value) => value,
        None => match text_prop_expr(node, "content-description")? {
            Some(value) => value,
            None => match find_prop_value(node, "glyph")
                .or_else(|| find_prop_value(node, "source"))
                .or_else(|| find_prop_value(node, "name"))
            {
                Some(LayoutPropValue::String(value)) if value.eq_ignore_ascii_case("spinner") => {
                    "\"Loading\"".to_string()
                }
                Some(LayoutPropValue::String(value)) => {
                    format!("\"{}\"", escape_kotlin_string(value))
                }
                _ => glyph.clone(),
            },
        },
    };

    let mut modifier =
        host_control_modifier_expr(node, style.as_ref()).unwrap_or_else(|| "Modifier".to_string());
    if let Some(size) = style.as_ref().and_then(|style| style.font_size.as_deref()) {
        write!(modifier, ".width(({size}).dp).height(({size}).dp)").unwrap();
    }

    let mut out = String::new();
    writeln!(out, "{pad}_mosaicIcon(").unwrap();
    writeln!(out, "{inner}glyph = {glyph},").unwrap();
    writeln!(out, "{inner}description = {description},").unwrap();
    writeln!(out, "{inner}modifier = {modifier},").unwrap();
    if let Some(tint) = style.as_ref().and_then(|style| style.text_color.as_deref()) {
        writeln!(out, "{inner}tint = {tint},").unwrap();
    }
    if let Some(size) = style.as_ref().and_then(|style| style.font_size.as_deref()) {
        writeln!(out, "{inner}fontSize = ({size}).sp,").unwrap();
    }
    writeln!(out, "{pad})").unwrap();
    Ok(out)
}

fn emit_text(
    node: &LayoutNode,
    depth: usize,
    text_ctx: Option<&TextStyleCtx>,
    for_payload: Option<ForPayloadScope<'_>>,
    part_styles: &PartStyleMap,
    // The part's own box modifiers (`ComposeStyle::modifier`), if styled.
    box_chain: Option<&str>,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let value_expr = match find_prop_value(node, "content") {
        Some(LayoutPropValue::String(s)) => format!("\"{}\"", escape_kotlin_string(s)),
        Some(LayoutPropValue::SlotRef(slot)) => to_camel_case_first_lower(slot),
        // A bare NAME is a variable, not a string (UI29 §3.3
        // `name_ref ::= NAME`). In
        //
        //     For ( each: slot: rows, as: row ) { Text ( content: row ) }
        //
        // each label must show that row's value, as React (`{row}`),
        // HTML (`{{row}}`) and XAML (`{x:Bind Row}`) do. This arm used to
        // fall through to `""`, so every row of the list was blank.
        //
        // Kotlin's own scoping gives UI29 §3.4's "For wins": the
        // `forEach { row -> … }` lambda parameter shadows a composable
        // parameter of the same name, and outside any loop the NAME reads
        // the component's own slot parameter, as React's destructured prop
        // does. A NAME bound by neither fails `kotlinc` with "Unresolved
        // reference", as React fails `tsc`.
        //
        // `Text(text: String)` takes only a String, and a bound value need
        // not be one: an `index:` binding is the `Double` shadow
        // (`val i: Double = _kotlinIdxi.toDouble()`) and a
        // `list<number>` element is a `Double`. A string template renders
        // any of them. It is a template rather than `.toString()` because
        // the emitter cannot see the value's type, and on the commonest
        // case, a `list<text>` element, `kotlinc` warns that `.toString()`
        // on a `String` is a "Redundant call of conversion method"; the
        // template is silent for every type:
        //
        //   authored                 emitted
        //   ------------------------ ------------------------------
        //   content: row             Text(text = "$row")
        //   content: row-item        Text(text = "$rowItem")
        //   content: i   (index:)    Text(text = "$i")      shows "0.0"
        //   content: display-name    Text(text = "$displayName")
        //
        // The binding is validated as a plain identifier first, so `$name`
        // can only ever interpolate that one variable.
        Some(LayoutPropValue::Keyword(name)) => {
            let binding = to_camel_case_first_lower(name);
            validate_safe_identifier(&binding).map_err(PipelineEmitError::UnsafeSlotName)?;
            format!("\"${binding}\"")
        }
        Some(LayoutPropValue::Expr(text)) => compose_collection_index_expr(text, for_payload),
        _ => "\"\"".to_string(),
    };
    // When an inherited/cell text style is in effect, emit the value
    // POSITIONALLY with the `color` / `fontFamily` / `fontSize` named
    // args appended (`Text(( v ), color = ..., fontFamily = ...)`).
    // With no styling, keep the labelled `Text(text = ...)` shape so the
    // styleless passthrough (e.g. FormulaBar) is byte-identical to before.
    // The modifier, in one order for every `Text`:
    //
    //   Modifier
    //     .fillMaxWidth() | .weight(f) | .wrapContentWidth(unbounded = true)
    //     <the part's own box chain: padding, background, clip, size, border>
    //     <semantics: a11y label / heading / hidden>
    //
    // The width decision goes first, as `emit_container` puts its UI59
    // floor first, so the part's padding and background sit inside the box
    // that decision sizes. At most one of the three applies: a part in a
    // Row takes a weight or the floor, one outside every Row may fill.
    let part = node.part_name.as_deref();
    let mut chain = String::from("Modifier");
    if part.is_some_and(|part| part_styles.text_align_fills(part)) {
        // A centred or end-aligned `Text` outside a Row is as wide as its
        // parent, as the stretched flex item it is on the web
        // (`text_parts_aligned`).
        chain.push_str(".fillMaxWidth()");
    } else if let Some(weight) = part.and_then(|part| part_styles.leaf_row_weight(part)) {
        // A percentage width in a Row is a share of it
        // (`leaf_parts_row_weighted`).
        write!(chain, ".weight({weight}f)").unwrap();
    } else if part.is_some_and(|part| part_styles.is_width_guarded(part)) {
        // UI59 §4 -- a bare `Text` is a leaf, so `emit_container`'s floor
        // never reaches it. Trestle's schedule text measured ZERO WIDTH at
        // 700 in the Board view for exactly that reason.
        chain.push_str(".wrapContentWidth(unbounded = true)");
    }
    // The part's own box: before, only its text style reached the `Text`,
    // and its padding, background, rounded corners, size and border were
    // dropped -- unreported, because the drop reporter lowers the same
    // properties for containers. Calendar's today badge (a 21px amber pill)
    // was never drawn on Compose.
    if let Some(box_chain) = box_chain {
        chain.push_str(box_chain);
    }
    if layout_node_is_accessibility_hidden(node) {
        chain.push_str(".clearAndSetSemantics { }");
    } else {
        let label = text_prop_expr(node, "a11y-label")?;
        let is_heading = matches!(
            find_prop_value(node, "a11y-role"),
            Some(LayoutPropValue::Keyword(value)) if value == "heading"
        );
        match (label, is_heading) {
            (Some(label), true) => write!(
                chain,
                ".clearAndSetSemantics {{ contentDescription = {label}; heading() }}"
            )
            .unwrap(),
            (Some(label), false) => {
                write!(chain, ".clearAndSetSemantics {{ contentDescription = {label} }}").unwrap()
            }
            (None, true) => chain.push_str(".semantics { heading() }"),
            (None, false) => {}
        }
    }
    let modifier = (chain != "Modifier").then_some(chain);
    let text_align = part.and_then(|part| part_styles.text_align(part));
    Ok(format!(
        "{pad}{}\n",
        text_call_aligned(&value_expr, text_ctx, modifier.as_deref(), text_align)
    ))
}

/// Mosaic loop indices are exposed as `number`, so Compose keeps the authored
/// binding as a `Double` for comparisons and an internal `Int` shadow for
/// Kotlin collection access. Route an expression such as `bodies[i]` through
/// that shadow while leaving ordinary arithmetic and comparisons untouched.
fn compose_collection_index_expr(
    expression: &str,
    for_payload: Option<ForPayloadScope<'_>>,
) -> String {
    let Some(index) = for_payload.and_then(|scope| scope.index) else {
        return expression.to_string();
    };
    let replacement = format!("[_kotlinIdx{index}]");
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

fn emit_host_input(
    node: &LayoutNode,
    depth: usize,
    component_name: &str,
    emits: &[EmitDecl],
    part_styles: &PartStyleMap,
    text_ctx: Option<&TextStyleCtx>,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let auto_focus = find_keyword_prop(node, "auto-focus").as_deref() == Some("true");
    let field_pad = "    ".repeat(depth + usize::from(auto_focus));
    let inner = "    ".repeat(depth + usize::from(auto_focus) + 1);
    let chain_indent = (depth + 2) * 4;
    let inherited_color = text_ctx.and_then(|t| t.color.as_deref());
    let style = compose_style_for_node(node, part_styles, None, chain_indent, inherited_color);
    let inherited_text = text_ctx.cloned().unwrap_or_default();
    let input_text = match &style {
        Some(s) => cell_text_style(&inherited_text, s),
        None => inherited_text,
    };

    let input_text = bound_text_style(node, input_text);
    let value_expr = text_prop_expr(node, "value")?.unwrap_or_else(|| "\"\"".to_string());

    let mut out = String::new();
    if auto_focus {
        writeln!(out, "{pad}_MosaicAutoFocus {{ _mosaicAutoFocusModifier ->").unwrap();
    }
    writeln!(out, "{field_pad}BasicTextField(").unwrap();
    writeln!(out, "{inner}value = {value_expr},").unwrap();

    // UI58 — a DIFFERENT affordance from `read-only`: a read-only field takes
    // keyboard focus and announces as editable-but-read-only; a disabled one
    // is skipped by focus and announces as unavailable (#14772).
    //
    // Compose spells it `enabled`, so the bound expression is negated.
    match find_prop_value(node, "disabled") {
        Some(LayoutPropValue::SlotRef(slot)) => {
            let camel = to_camel_case_first_lower(slot);
            writeln!(out, "{inner}enabled = !_mosaicTruthy({camel}),").unwrap();
        }
        Some(LayoutPropValue::Keyword(k)) if k == "true" => {
            writeln!(out, "{inner}enabled = false,").unwrap();
        }
        _ => {}
    }

    let multiline = matches!(
        find_prop_value(node, "multiline"),
        Some(LayoutPropValue::Keyword(value)) if value == "true"
    );
    if multiline {
        // BasicTextField is multiline by default, but emitting the contract
        // explicitly prevents a future default change and gives editor-shaped
        // inputs a useful native minimum without app-specific Compose code.
        writeln!(out, "{inner}singleLine = false,").unwrap();
        writeln!(out, "{inner}minLines = 8,").unwrap();
    }

    // onChange — wraps the new value in a dispatched event whose
    // case mirrors the .mil declaration.  The strict-Flux contract
    // matches mosaic-emit-flutter's `dispatch(<Component>Event<Case>(value:
    // value))` shape — same naming, same arity, same idiomatic shape
    // adapted to Kotlin's `data class` / `data object`.
    if let Some(emit_name) = find_emit_ref_prop(node, "onChange") {
        let case = pascalize(&strip_on_prefix(emit_name));
        validate_safe_identifier(&case).map_err(PipelineEmitError::UnsafeEmitName)?;
        let arity = emits
            .iter()
            .find(|e| e.name == *emit_name)
            .map(|e| e.params.len())
            .unwrap_or(0);
        let dispatch_call = if arity == 0 {
            format!("{component_name}Event.{case}")
        } else {
            format!("{component_name}Event.{case}(v)")
        };
        writeln!(
            out,
            "{inner}onValueChange = {{ v -> dispatch({dispatch_call}) }},"
        )
        .unwrap();
    } else {
        // Without an onChange we still need an onValueChange to
        // satisfy BasicTextField's required parameter — emit a
        // no-op closure.
        writeln!(out, "{inner}onValueChange = {{ }},").unwrap();
    }

    // onCommit — "the user finished editing" (Enter). A zero-argument event is
    // dispatched as a data object; a one-argument event receives the input's
    // current controlled value. This supports both toolkit inputs and native
    // editing primitives such as Grid.Cell's `onCommit(value: text)`. Compose
    // has no free-standing submit on a BasicTextField, so wire it to the soft
    // keyboard's Done IME action and make the field single-line, so Enter (soft or
    // hardware keyboard) fires the commit instead of inserting a newline. Without
    // this the generated field could take keystrokes but never dispatch onCommit —
    // the host's write-through / recompute was unreachable. Mirrors the SwiftUI
    // emitter's `.onSubmit { dispatch(.commit) }`.
    //
    // A multiline field keeps the IME's newline key instead: `ImeAction.Done`
    // would replace it, so a soft keyboard could no longer start a new line,
    // and Enter commits a text area on no backend (#15930). It commits on
    // UI25 §4's Ctrl/Cmd+Enter instead, through the key handler appended to
    // the modifier below (`multiline_commit`).
    let mut multiline_commit = None;
    if let Some(emit_name) = find_emit_ref_prop(node, "onCommit") {
        let case = pascalize(&strip_on_prefix(emit_name));
        validate_safe_identifier(&case).map_err(PipelineEmitError::UnsafeEmitName)?;
        let emit = emits.iter().find(|e| e.name == *emit_name);
        let dispatch_call = match emit.and_then(|e| e.params.first()) {
            None => format!("{component_name}Event.{case}"),
            Some(param) => {
                let payload = match &param.r#type {
                    EmitPayloadType::Text
                    | EmitPayloadType::Color
                    | EmitPayloadType::Component(_) => value_expr.clone(),
                    EmitPayloadType::Number => {
                        format!("({value_expr}).toDoubleOrNull() ?: 0.0")
                    }
                    EmitPayloadType::Bool => format!("_mosaicTruthy({value_expr})"),
                };
                format!("{component_name}Event.{case}({payload})")
            }
        };
        if multiline {
            multiline_commit = Some(dispatch_call);
        } else {
            writeln!(out, "{inner}singleLine = true,").unwrap();
            writeln!(
                out,
                "{inner}keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),"
            )
            .unwrap();
            writeln!(
                out,
                "{inner}keyboardActions = KeyboardActions(onDone = {{ dispatch({dispatch_call}) }}),"
            )
            .unwrap();
        }
    }

    let fills = node
        .part_name
        .as_deref()
        .is_some_and(|part| part_styles.fills_width(part));
    let row_weight = node
        .part_name
        .as_deref()
        .and_then(|part| part_styles.leaf_row_weight(part));
    let mut modifier_expr =
        host_control_modifier_expr_filling(node, style.as_ref(), fills, row_weight);
    if let Some(accessible_label) = text_prop_expr(node, "a11y-label")? {
        let base = modifier_expr.unwrap_or_else(|| "Modifier".to_string());
        modifier_expr = Some(format!(
            "{base}.semantics {{ contentDescription = {accessible_label} }}"
        ));
    }
    // A text area's hardware-keyboard commit (UI25 §4): Ctrl+Enter, or
    // Cmd+Enter on macOS. A *preview* key handler runs on the way down to
    // the focused node, so it sees the key before BasicTextField inserts a
    // newline, and returning `true` consumes the chord. Bare Enter returns
    // `false` and reaches the field as a line break. `NumPadEnter` is the
    // keypad's Enter; only KeyDown commits, so one press dispatches once.
    if let Some(dispatch_call) = multiline_commit {
        let base = modifier_expr.unwrap_or_else(|| "Modifier".to_string());
        modifier_expr = Some(format!(
            "{base}.onPreviewKeyEvent {{ event -> if (event.type == KeyEventType.KeyDown && (event.key == Key.Enter || event.key == Key.NumPadEnter) && (event.isCtrlPressed || event.isMetaPressed)) {{ dispatch({dispatch_call}); true }} else false }}"
        ));
    }
    if let Some(modifier) = modifier_expr {
        let modifier = if auto_focus {
            format!("{modifier}.then(_mosaicAutoFocusModifier)")
        } else {
            modifier
        };
        writeln!(out, "{inner}modifier = {modifier},").unwrap();
    } else if auto_focus {
        writeln!(out, "{inner}modifier = _mosaicAutoFocusModifier,").unwrap();
    }
    if let Some(text_style) = input_text.text_style_expr() {
        writeln!(out, "{inner}textStyle = {text_style},").unwrap();
    }

    if let Some(placeholder) = text_prop_expr(node, "placeholder")? {
        writeln!(out, "{inner}decorationBox = {{ innerTextField ->").unwrap();
        writeln!(out, "{inner}    Box {{").unwrap();
        writeln!(out, "{inner}        if ({value_expr}.isEmpty()) {{").unwrap();
        // The placeholder wears the field's own text style, its colour dimmed
        // to 60% as a browser draws `::placeholder` (#14798). It used to take
        // only a bound font size, so on a dark theme "What needs doing?" sat
        // in Material's black while the typed text was light. An unstyled
        // field keeps the plain `Text(text = …)`.
        let mut placeholder_text = input_text.clone();
        if let Some(color) = &placeholder_text.color {
            placeholder_text.color = Some(format!("({color}).copy(alpha = 0.6f)"));
        }
        writeln!(out, "{inner}            {}", text_call(&placeholder, Some(&placeholder_text), None)).unwrap();
        writeln!(out, "{inner}        }}").unwrap();
        writeln!(out, "{inner}        innerTextField()").unwrap();
        writeln!(out, "{inner}    }}").unwrap();
        writeln!(out, "{inner}}},").unwrap();
    }

    // read-only -> enabled when the optional flag is not explicitly true.
    if find_prop_value(node, "read-only").is_some() {
        let read_only = bool_prop_expr(node, "read-only", "false")?;
        writeln!(out, "{inner}enabled = !({read_only}),").unwrap();
    }

    writeln!(out, "{field_pad})").unwrap();
    if auto_focus {
        writeln!(out, "{pad}}}").unwrap();
    }
    Ok(out)
}

fn emit_host_button(
    node: &LayoutNode,
    depth: usize,
    component_name: &str,
    emits: &[EmitDecl],
    part_styles: &PartStyleMap,
    text_ctx: Option<&TextStyleCtx>,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let chain_indent = (depth + 2) * 4;
    let inherited_color = text_ctx.and_then(|t| t.color.as_deref());
    let style = compose_style_for_node(node, part_styles, None, chain_indent, inherited_color);
    let inherited_text = text_ctx.cloned().unwrap_or_default();
    let label_text = match &style {
        Some(s) => cell_text_style(&inherited_text, s),
        None => inherited_text,
    };

    let label_text = bound_text_style(node, label_text);
    // onTap → onClick dispatch
    let on_click = if let Some(emit_name) =
        find_emit_ref_prop(node, "onClick").or_else(|| find_emit_ref_prop(node, "onTap"))
    {
        let case = pascalize(&strip_on_prefix(emit_name));
        validate_safe_identifier(&case).map_err(PipelineEmitError::UnsafeEmitName)?;
        let arity = emits
            .iter()
            .find(|e| e.name == *emit_name)
            .map(|e| e.params.len())
            .unwrap_or(0);
        if arity == 0 {
            format!("dispatch({component_name}Event.{case})")
        } else if arity == 1 {
            match host_button_single_payload_expr(emit_name, emits, for_payload) {
                Some(payload) => format!("dispatch({component_name}Event.{case}({payload}))"),
                None => format!("dispatch({component_name}Event.{case}(/* TODO: payload */))"),
            }
        } else {
            format!("dispatch({component_name}Event.{case}(/* TODO: payload */))")
        }
    } else {
        "/* no onClick bound */".to_string()
    };

    let label = match find_prop_value(node, "label") {
        Some(LayoutPropValue::String(s)) => format!("\"{}\"", escape_kotlin_string(s)),
        Some(LayoutPropValue::SlotRef(slot)) => to_camel_case_first_lower(slot),
        Some(LayoutPropValue::Keyword(name)) => to_camel_case_first_lower(name),
        Some(LayoutPropValue::Expr(text)) => text.trim().to_string(),
        _ => "\"\"".to_string(),
    };
    let enabled_expr = disabled_prop_enabled_expr(node)?;

    // An authored background has to reach a Button through `buttonColors`,
    // not through the modifier. Material's Button draws its own container
    // on top of whatever `Modifier.background` put down, so the authored
    // colour was reaching the generated source and never the screen -- every
    // button rendered Material's default primary instead (#14912).
    //
    // The colour expression is MOVED rather than re-derived: `compose_box_style`
    // already folded any `state hover`/`state active` layers into one
    // `if/else` chain, and reusing it verbatim keeps the two channels from
    // drifting. The modifier segment it came from is removed, so the emitted
    // source says what actually happens.
    //
    // `backgroundColor` is Material 2's parameter name; this emitter targets
    // `androidx.compose.material`, not material3's `containerColor`.
    //
    // `disabledBackgroundColor` is the SAME expression. Left out, a disabled
    // button fell back to Material's `onSurface` at 12% alpha over the light
    // theme's surface -- near-white on Engram's dark Collection panel ("Delete
    // note" / "Delete note type" while nothing is selected). On the web a
    // disabled button keeps its authored background unless the package styles
    // `state disabled`; so does this.
    let mut style = style;
    let button_colors = match style.as_mut().and_then(|s| {
        s.background
            .take()
            .map(|(expr, segment)| (expr, segment, &mut s.modifier))
    }) {
        Some((expr, segment, modifier)) => {
            *modifier = modifier.replace(&segment, "");
            Some(format!(
                "ButtonDefaults.buttonColors(backgroundColor = {expr}, disabledBackgroundColor = {expr})"
            ))
        }
        None => None,
    };

    let fills = node
        .part_name
        .as_deref()
        .is_some_and(|part| part_styles.fills_width(part));
    let row_weight = node
        .part_name
        .as_deref()
        .and_then(|part| part_styles.leaf_row_weight(part));
    let mut modifier_expr =
        host_control_modifier_expr_filling(node, style.as_ref(), fills, row_weight);
    // UI59 §4 -- the floor reaches leaves too. `emit_container` applies it
    // for container children; a `Button` is emitted here instead and got
    // nothing, so `Delete` measured ZERO WIDTH at 1280 -- the declared
    // acceptance viewport -- in the Board view.
    if node
        .part_name
        .as_deref()
        .map(|part| part_styles.is_width_guarded(part))
        .unwrap_or(false)
    {
        let base = modifier_expr.unwrap_or_else(|| "Modifier".to_string());
        modifier_expr = Some(format!("{base}.wrapContentWidth(unbounded = true)"));
    }
    let mut semantics: Vec<String> = Vec::new();
    if let Some(accessible_label) = text_prop_expr(node, "a11y-label")? {
        // A name that is only known at run time can be empty, and an empty
        // contentDescription is not "no description" to every accessibility
        // service. Set it only when there is something to say, so the
        // button's own Text names it otherwise (#15427). A literal "" is
        // dropped outright.
        match find_prop_value(node, "a11y-label") {
            Some(LayoutPropValue::String(text)) if text.is_empty() => {}
            Some(LayoutPropValue::String(_)) => {
                semantics.push(format!("contentDescription = {accessible_label}"))
            }
            _ => semantics.push(format!(
                "({accessible_label}).toString().takeIf {{ it.isNotEmpty() }}?.let {{ contentDescription = it }}"
            )),
        }
    }
    // UI86: the application-owned selected state. `this.` because a slot
    // named `selected` would otherwise shadow the semantics property.
    if let Some(selected) = host_button_selected_expr(node)? {
        semantics.push(format!("this.selected = {selected}"));
    }
    if !semantics.is_empty() {
        let base = modifier_expr.unwrap_or_else(|| "Modifier".to_string());
        modifier_expr = Some(format!("{base}.semantics {{ {} }}", semantics.join("; ")));
    }

    let mut out = String::new();
    if enabled_expr.is_some() || modifier_expr.is_some() || button_colors.is_some() {
        writeln!(out, "{pad}Button(").unwrap();
        writeln!(out, "{inner}onClick = {{ {on_click} }},").unwrap();
        if let Some(enabled) = enabled_expr {
            writeln!(out, "{inner}enabled = {enabled},").unwrap();
        }
        if let Some(colors) = button_colors {
            writeln!(out, "{inner}colors = {colors},").unwrap();
            // An authored background means an authored look: Material's
            // default elevation would add a drop shadow no other backend
            // draws (a web button casts none unless its style asks). Every
            // light-theme nav tab and task-row button carried one. A part that
            // does author `elevation` still gets it, through `Modifier.shadow`
            // in its own chain (UI41); an unstyled button keeps Material's.
            writeln!(out, "{inner}elevation = null,").unwrap();
        }
        if let Some(modifier) = modifier_expr {
            writeln!(out, "{inner}modifier = {modifier},").unwrap();
        }
        writeln!(out, "{pad}) {{").unwrap();
    } else {
        writeln!(out, "{pad}Button(onClick = {{ {on_click} }}) {{").unwrap();
    }
    writeln!(out, "{inner}{}", text_call(&label, Some(&label_text), None)).unwrap();
    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

fn host_control_modifier_expr(node: &LayoutNode, style: Option<&ComposeStyle>) -> Option<String> {
    host_control_modifier_expr_filling(node, style, false, None)
}

/// [`host_control_modifier_expr`] for a control that may fill its parent's
/// width ([`parts_filling_width`]) or, in a Row, take a share of it
/// ([`leaf_parts_row_weighted`]). Either goes FIRST, as the container
/// default does, and only when the chain does not already decide the width
/// (`chain_sets_own_width`): a `max-width` emits its own
/// `widthIn(max).fillMaxWidth()`, and the order of those two is not
/// symmetric (#14833). The two never meet: a part in a Row is left out of
/// the fill set, and one outside every Row has no weight.
fn host_control_modifier_expr_filling(
    node: &LayoutNode,
    style: Option<&ComposeStyle>,
    fill_width: bool,
    row_weight: Option<&str>,
) -> Option<String> {
    let mut modifier = String::from("Modifier");
    let chain = style.map(|s| s.modifier.as_str()).unwrap_or("");
    if !chain_sets_own_width(chain) {
        if let Some(weight) = row_weight {
            write!(modifier, ".weight({weight}f)").unwrap();
        } else if fill_width {
            modifier.push_str(".fillMaxWidth()");
        }
    }
    modifier.push_str(chain);
    if let Some(part) = &node.part_name {
        write!(modifier, ".testTag(\"{}\")", escape_kotlin_string(part)).unwrap();
    }
    (modifier != "Modifier").then_some(modifier)
}

fn host_button_single_payload_expr(
    emit_name: &str,
    emits: &[EmitDecl],
    for_payload: Option<ForPayloadScope<'_>>,
) -> Option<String> {
    let param_type = emits
        .iter()
        .find(|e| e.name == emit_name)
        .and_then(|e| e.params.first())
        .map(|p| &p.r#type)?;
    let scope = for_payload?;
    match param_type {
        EmitPayloadType::Text | EmitPayloadType::Color | EmitPayloadType::Component(_) => {
            Some(scope.item.to_string())
        }
        EmitPayloadType::Number => scope.index.map(str::to_string),
        EmitPayloadType::Bool => None,
    }
}

/// Lower `HostLink` to Compose's native annotated-text link API.
///
/// External links use `LinkAnnotation.Url`, which opens through the platform
/// `UriHandler`. Internal links use `LinkAnnotation.Clickable` and dispatch the
/// declared Mosaic event without opening a browser. Both shapes retain native
/// link semantics instead of presenting navigation as a button.
#[allow(clippy::too_many_arguments)]
fn emit_host_link(
    node: &LayoutNode,
    depth: usize,
    component_name: &str,
    emits: &[EmitDecl],
    part_styles: &PartStyleMap,
    text_ctx: Option<&TextStyleCtx>,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    if !node.children.is_empty() && find_prop_value(node, "label").is_none() {
        return Err(PipelineEmitError::UnsupportedHostLink(
            "child composables require a serializable inline-content contract; use label for now"
                .to_string(),
        ));
    }

    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let chain_indent = (depth + 2) * 4;
    let inherited_color = text_ctx.and_then(|text| text.color.as_deref());
    let style = compose_style_for_node(node, part_styles, None, chain_indent, inherited_color);
    let inherited_text = text_ctx.cloned().unwrap_or_default();
    let link_text = match &style {
        Some(style) => cell_text_style(&inherited_text, style),
        None => inherited_text,
    };

    let href = host_link_href_expr(node)?.unwrap_or_else(|| "\"\"".to_string());
    let label = host_link_text_prop_expr(node, "label")?.unwrap_or_else(|| href.clone());
    let external = bool_prop_expr(node, "external", "true")?;
    let on_activate = host_link_on_activate(node, component_name, emits, for_payload, &href)?;
    let modifier =
        host_control_modifier_expr(node, style.as_ref()).unwrap_or_else(|| "Modifier".to_string());
    let text_style = link_text
        .text_style_expr()
        .unwrap_or_else(|| "TextStyle.Default".to_string());

    let mut out = String::new();
    writeln!(out, "{pad}_mosaicHostLink(").unwrap();
    writeln!(out, "{inner}href = {href},").unwrap();
    writeln!(out, "{inner}label = {label},").unwrap();
    writeln!(out, "{inner}external = {external},").unwrap();
    writeln!(out, "{inner}modifier = {modifier},").unwrap();
    writeln!(out, "{inner}textStyle = {text_style},").unwrap();
    if let Some(dispatch) = on_activate {
        writeln!(out, "{inner}onActivate = {{ {dispatch} }},").unwrap();
    }
    writeln!(out, "{pad})").unwrap();
    Ok(out)
}

fn host_link_text_prop_expr(
    node: &LayoutNode,
    name: &str,
) -> Result<Option<String>, PipelineEmitError> {
    match find_prop_value(node, name) {
        Some(LayoutPropValue::String(value)) => {
            Ok(Some(format!("\"{}\"", escape_kotlin_string(value))))
        }
        Some(LayoutPropValue::SlotRef(slot)) | Some(LayoutPropValue::Keyword(slot)) => {
            let identifier = to_camel_case_first_lower(slot);
            validate_safe_identifier(&identifier).map_err(PipelineEmitError::UnsafeSlotName)?;
            Ok(Some(identifier))
        }
        Some(LayoutPropValue::Expr(expression)) => Ok(Some(expression.clone())),
        _ => Ok(None),
    }
}

/// #13052: the `href`-specific analogue of [`host_link_text_prop_expr`]
/// above -- identical except a literal `String` is checked against the
/// URI scheme allowlist first. `label` keeps using the generic
/// function since it's never handed to `uriHandler.openUri`.
fn host_link_href_expr(node: &LayoutNode) -> Result<Option<String>, PipelineEmitError> {
    if let Some(LayoutPropValue::String(value)) = find_prop_value(node, "href") {
        if has_disallowed_uri_scheme(value) {
            return Err(PipelineEmitError::UnsupportedHostLink(format!(
                "href {value:?} uses a disallowed URI scheme -- only http, https, mailto, \
                 or a relative reference are allowed"
            )));
        }
    }
    host_link_text_prop_expr(node, "href")
}

/// #13052: does `href` carry an explicit URI scheme outside the
/// `http`/`https`/`mailto` allowlist? A relative reference (no scheme
/// at all -- `"#"`, a route path) returns `false`, since a relative
/// reference never reaches `uriHandler.openUri` as an external
/// navigation target in the first place (see `_mosaicHostLink`'s
/// runtime guard, which only gates the `external == true` branch).
/// Only a *present, disallowed* scheme (`javascript:`, `data:`,
/// `intent:`, a custom protocol handler, ...) returns `true`.
///
/// Security-review hardening: normalizes exactly like the WHATWG URL
/// parser does before looking for a scheme -- trims leading/trailing
/// C0-control-or-space and strips every embedded tab/CR/LF. Without
/// this, `" javascript:alert(1)"` or `"java\tscript:alert(1)"` fails
/// the alphabetic-first-character check below and gets classified as
/// "no scheme, therefore a safe relative reference" -- but a real
/// consumer strips that same whitespace before parsing the scheme, so
/// it actually navigates as `javascript:`. A first review pass of
/// #13052 missed this; caught and fixed in the same PR. The matching
/// runtime `_mosaicIsSafeUri` Kotlin helper normalizes identically.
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

fn host_link_on_activate(
    node: &LayoutNode,
    component_name: &str,
    emits: &[EmitDecl],
    for_payload: Option<ForPayloadScope<'_>>,
    href: &str,
) -> Result<Option<String>, PipelineEmitError> {
    let Some(emit_name) = find_emit_ref_prop(node, "onActivate") else {
        return Ok(None);
    };
    let case = pascalize(&strip_on_prefix(emit_name));
    validate_safe_identifier(&case).map_err(PipelineEmitError::UnsafeEmitName)?;
    let Some(emit) = emits.iter().find(|emit| emit.name == emit_name) else {
        return Ok(Some(format!("dispatch({component_name}Event.{case})")));
    };
    if emit.params.is_empty() {
        return Ok(Some(format!("dispatch({component_name}Event.{case})")));
    }

    let args = emit
        .params
        .iter()
        .map(|param| host_link_payload_expr(param, for_payload, href))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(format!(
        "dispatch({component_name}Event.{case}({}))",
        args.join(", ")
    )))
}

fn host_link_payload_expr(
    param: &mosmodel_compiler::EmitParam,
    for_payload: Option<ForPayloadScope<'_>>,
    href: &str,
) -> Result<String, PipelineEmitError> {
    let field = to_camel_case_first_lower(&param.name);
    validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
    if field == "href" {
        return match param.r#type {
            EmitPayloadType::Text | EmitPayloadType::Color => Ok(href.to_string()),
            _ => Err(PipelineEmitError::UnsupportedHostLink(format!(
                "event field '{}' must be text-compatible to receive href",
                param.name
            ))),
        };
    }

    match &param.r#type {
        EmitPayloadType::Number => for_payload
            .and_then(|scope| scope.index)
            .map(str::to_string)
            .ok_or_else(|| {
                PipelineEmitError::UnsupportedHostLink(format!(
                    "numeric event field '{}' requires an enclosing For index",
                    param.name
                ))
            }),
        EmitPayloadType::Text | EmitPayloadType::Color => Ok(for_payload
            .map(|scope| scope.item.to_string())
            .unwrap_or_else(|| href.to_string())),
        EmitPayloadType::Bool | EmitPayloadType::Component(_) => {
            Err(PipelineEmitError::UnsupportedHostLink(format!(
                "cannot synthesize event field '{}' from a link activation",
                param.name
            )))
        }
    }
}

/// Lower `HostDialog` to Compose's native overlay primitives.
///
/// Modal dialogs use `Dialog`, which supplies platform focus trapping,
/// keyboard dismissal, and backdrop behavior. The contract's compile-time
/// `modal: false` variant uses `Popup` so the rest of the app remains
/// interactive. In both cases the title is a semantic heading and the body is
/// walked normally, preserving nested Mosaic controls and styles.
#[allow(clippy::too_many_arguments)]
fn emit_host_dialog(
    node: &LayoutNode,
    depth: usize,
    component_name: &str,
    emits: &[EmitDecl],
    part_styles: &PartStyleMap,
    table_ctx: Option<&TableContext>,
    text_ctx: Option<&TextStyleCtx>,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let content = "    ".repeat(depth + 2);
    let body = "    ".repeat(depth + 3);
    let open = bool_prop_expr(node, "open", "false")?;
    let dismiss = bool_prop_expr(node, "dismiss-on-backdrop", "true")?;
    let modal = match find_prop_value(node, "modal") {
        None => true,
        Some(LayoutPropValue::Keyword(value)) if value == "true" => true,
        Some(LayoutPropValue::Keyword(value)) if value == "false" => false,
        Some(_) => {
            return Err(PipelineEmitError::UnsupportedHostDialog(
                "modal must be the compile-time keyword true or false".to_string(),
            ));
        }
    };
    let on_open = host_dialog_dispatch(node, "onOpen", component_name, emits)?;
    let on_close = host_dialog_dispatch(node, "onClose", component_name, emits)?
        .unwrap_or_else(|| "/* no onClose bound */".to_string());
    let title = text_prop_expr(node, "title")?;

    let chain_indent = (depth + 4) * 4;
    let inherited_color = text_ctx.and_then(|text| text.color.as_deref());
    let style = compose_style_for_node(node, part_styles, None, chain_indent, inherited_color);
    let modifier =
        host_control_modifier_expr(node, style.as_ref()).unwrap_or_else(|| "Modifier".to_string());
    let child_text = match &style {
        Some(style) => Some(cell_text_style(
            &text_ctx.cloned().unwrap_or_default(),
            style,
        )),
        None => text_ctx.cloned(),
    };

    let mut out = String::new();
    writeln!(out, "{pad}if ({open}) {{").unwrap();
    if modal {
        writeln!(out, "{inner}Dialog(").unwrap();
        writeln!(out, "{content}onDismissRequest = {{ {on_close} }},").unwrap();
        writeln!(out, "{content}properties = DialogProperties(").unwrap();
        writeln!(out, "{body}dismissOnBackPress = {dismiss},").unwrap();
        writeln!(out, "{body}dismissOnClickOutside = {dismiss},").unwrap();
        writeln!(out, "{content}),").unwrap();
        writeln!(out, "{inner}) {{").unwrap();
    } else {
        writeln!(out, "{inner}Popup(").unwrap();
        writeln!(out, "{content}alignment = Alignment.Center,").unwrap();
        writeln!(out, "{content}onDismissRequest = {{ {on_close} }},").unwrap();
        writeln!(out, "{content}properties = PopupProperties(").unwrap();
        writeln!(out, "{body}focusable = true,").unwrap();
        writeln!(out, "{body}dismissOnBackPress = {dismiss},").unwrap();
        writeln!(out, "{body}dismissOnClickOutside = {dismiss},").unwrap();
        writeln!(out, "{content}),").unwrap();
        writeln!(out, "{inner}) {{").unwrap();
    }
    if let Some(dispatch) = on_open {
        writeln!(out, "{content}LaunchedEffect(Unit) {{ {dispatch} }}").unwrap();
    }
    writeln!(out, "{content}Surface(").unwrap();
    writeln!(out, "{body}modifier = {modifier},").unwrap();
    writeln!(out, "{body}shape = MaterialTheme.shapes.medium,").unwrap();
    writeln!(out, "{body}elevation = 8.dp,").unwrap();
    writeln!(out, "{content}) {{").unwrap();
    writeln!(out, "{body}Column(modifier = Modifier.padding(24.dp)) {{").unwrap();
    if let Some(title) = title {
        let title_pad = "    ".repeat(depth + 4);
        writeln!(
            out,
            "{title_pad}Text(text = {title}, style = MaterialTheme.typography.h6, modifier = Modifier.semantics {{ heading() }})"
        )
        .unwrap();
    }
    out.push_str(&emit_children_compose(
        &node.children,
        depth + 4,
        component_name,
        emits,
        part_styles,
        table_ctx,
        child_text.as_ref(),
        for_payload,
        None,
        false,
    )?);
    writeln!(out, "{body}}}").unwrap();
    writeln!(out, "{content}}}").unwrap();
    writeln!(out, "{inner}}}").unwrap();
    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

fn host_dialog_dispatch(
    node: &LayoutNode,
    prop_name: &str,
    component_name: &str,
    emits: &[EmitDecl],
) -> Result<Option<String>, PipelineEmitError> {
    let Some(emit_name) = find_emit_ref_prop(node, prop_name) else {
        return Ok(None);
    };
    let case = pascalize(&strip_on_prefix(emit_name));
    validate_safe_identifier(&case).map_err(PipelineEmitError::UnsafeEmitName)?;
    if let Some(emit) = emits.iter().find(|emit| emit.name == emit_name) {
        if !emit.params.is_empty() {
            return Err(PipelineEmitError::UnsupportedHostDialog(format!(
                "{prop_name} event '{emit_name}' must not declare payload fields"
            )));
        }
    }
    Ok(Some(format!("dispatch({component_name}Event.{case})")))
}

/// Whether `indeterminate:` is authored in a form the emitter can act
/// on, and if so, the Kotlin boolean expression that is `true` while
/// the checkbox should render mixed. Mirrors `bool_prop_expr`'s
/// `SlotRef`/`Expr` → `_mosaicTruthy(...)` convention, and XAML's
/// `IsThreeState` treatment: a `SlotRef`/`Expr` value can't be
/// evaluated at compile time, so its *presence* unconditionally routes
/// to `TriStateCheckbox` — the runtime value decides which
/// `ToggleableState` is actually shown.
fn checkbox_indeterminate_expr(node: &LayoutNode) -> Result<Option<String>, PipelineEmitError> {
    match find_prop_value(node, "indeterminate") {
        Some(LayoutPropValue::Keyword(k)) if k == "true" => Ok(Some("true".to_string())),
        Some(LayoutPropValue::SlotRef(slot)) => {
            let camel = to_camel_case_first_lower(slot);
            validate_safe_identifier(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
            Ok(Some(format!("_mosaicTruthy({camel})")))
        }
        Some(LayoutPropValue::Expr(expr)) => Ok(Some(format!("_mosaicTruthy({expr})"))),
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

/// The Kotlin `Boolean` for a `HostButton`'s `selected:` (UI86), or `None`
/// when the prop is absent or is not a state (a string or number, which the
/// artifact builder reports). Loop bindings are accepted as well as slots,
/// unlike `bool_prop_expr`, because the toolkit's call sites are inside
/// `For`.
fn host_button_selected_expr(node: &LayoutNode) -> Result<Option<String>, PipelineEmitError> {
    match find_prop_value(node, "selected") {
        Some(LayoutPropValue::Keyword(k)) if k == "true" || k == "false" => Ok(Some(k.clone())),
        Some(LayoutPropValue::SlotRef(name)) | Some(LayoutPropValue::Keyword(name)) => {
            let camel = to_camel_case_first_lower(name);
            validate_safe_identifier(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
            Ok(Some(format!("_mosaicTruthy({camel})")))
        }
        Some(LayoutPropValue::Expr(expr)) if !expr.trim().is_empty() => {
            Ok(Some(format!("_mosaicTruthy({expr})")))
        }
        _ => Ok(None),
    }
}

/// Whether a `HostButton`'s authored `selected:` reaches
/// `semantics { selected }`. The artifact builder asks this same predicate.
pub fn host_button_selected_is_native(node: &LayoutNode) -> bool {
    matches!(host_button_selected_expr(node), Ok(Some(_)))
}

fn layout_has_button_selected(node: &LayoutNode) -> bool {
    (node.tag == "HostButton" && host_button_selected_is_native(node))
        || node.children.iter().any(layout_has_button_selected)
}

fn layout_has_checkbox_indeterminate(node: &LayoutNode) -> bool {
    (node.tag == "HostCheckbox" && host_checkbox_has_native_semantics(node))
        || node
            .children
            .iter()
            .any(layout_has_checkbox_indeterminate)
}

fn emit_host_checkbox(
    node: &LayoutNode,
    depth: usize,
    component_name: &str,
    emits: &[EmitDecl],
    part_styles: &PartStyleMap,
    text_ctx: Option<&TextStyleCtx>,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let chain_indent = (depth + 2) * 4;
    let inherited_color = text_ctx.and_then(|t| t.color.as_deref());
    let style = compose_style_for_node(node, part_styles, None, chain_indent, inherited_color);
    let inherited_text = text_ctx.cloned().unwrap_or_default();
    let label_text = match &style {
        Some(s) => cell_text_style(&inherited_text, s),
        None => inherited_text,
    };
    let checked_expr = bool_prop_expr(node, "checked", "false")?;
    let enabled_expr = disabled_prop_enabled_expr(node)?;
    let indeterminate_expr = checkbox_indeterminate_expr(node)?;

    // `widget_name` + the two lines that differ between a plain
    // two-state `Checkbox` (checked/onCheckedChange) and a
    // `TriStateCheckbox` (state/onClick). `TriStateCheckbox.onClick`
    // takes no argument — unlike `Checkbox.onCheckedChange`'s `checked`
    // lambda parameter — so the dispatched "new checked" value is
    // computed inline from the same `ToggleableState` expression used
    // for `state =`: clicking always resolves *out of* Indeterminate,
    // toggling towards On unless already On.
    let (widget_name, state_line, action_line) = match &indeterminate_expr {
        Some(cond) => {
            let toggle_state_expr = format!(
                "if ({cond}) ToggleableState.Indeterminate else if ({checked_expr}) ToggleableState.On else ToggleableState.Off"
            );
            let new_checked_expr = format!("({toggle_state_expr}) != ToggleableState.On");
            let on_click = match find_emit_ref_prop(node, "onToggle") {
                Some(emit_name) => checkbox_toggle_dispatch(
                    emit_name,
                    emits,
                    component_name,
                    for_payload,
                    &new_checked_expr,
                )?
                .0,
                None => "/* no onToggle bound */".to_string(),
            };
            (
                "TriStateCheckbox",
                format!("state = {toggle_state_expr},"),
                format!("onClick = {{ {on_click} }},"),
            )
        }
        None => {
            // `onCheckedChange` hands the lambda the new state; it is named
            // only when the dispatch sends it, so an index payload does not
            // leave an unused `checked` behind.
            let (on_checked, uses_checked) = match find_emit_ref_prop(node, "onToggle") {
                Some(emit_name) => checkbox_toggle_dispatch(
                    emit_name,
                    emits,
                    component_name,
                    for_payload,
                    "checked",
                )?,
                None => ("/* no onToggle bound */".to_string(), false),
            };
            let lambda_param = if uses_checked { "checked" } else { "_" };
            (
                "Checkbox",
                format!("checked = {checked_expr},"),
                format!("onCheckedChange = {{ {lambda_param} -> {on_checked} }},"),
            )
        }
    };

    let mut checkbox_lines = Vec::new();
    checkbox_lines.push(format!("{inner}{widget_name}("));
    checkbox_lines.push(format!("{inner}    {state_line}"));
    checkbox_lines.push(format!("{inner}    {action_line}"));
    if let Some(enabled) = enabled_expr.as_deref() {
        checkbox_lines.push(format!("{inner}    enabled = {enabled},"));
    }
    checkbox_lines.push(format!("{inner})"));

    if let Some(label) = text_prop_expr(node, "label")? {
        let mut out = String::new();
        if let Some(style) = &style {
            if !style.modifier.is_empty() {
                writeln!(out, "{pad}Row(").unwrap();
                writeln!(out, "{inner}modifier = Modifier{},", style.modifier).unwrap();
                // The label sits beside the control's centre, as an inline
                // `<label>` does on the web -- not at the top of Material's
                // 48dp touch target (Engram's leech-action radios).
                writeln!(out, "{inner}verticalAlignment = Alignment.CenterVertically,").unwrap();
                writeln!(out, "{pad}) {{").unwrap();
            } else {
                writeln!(out, "{pad}Row(modifier = Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {{").unwrap();
            }
        } else {
            writeln!(out, "{pad}Row(modifier = Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {{").unwrap();
        }
        for line in checkbox_lines {
            writeln!(out, "{line}").unwrap();
        }
        writeln!(out, "{inner}{}", text_call(&label, Some(&label_text), None)).unwrap();
        writeln!(out, "{pad}}}").unwrap();
        Ok(out)
    } else {
        let mut out = String::new();
        writeln!(out, "{pad}{widget_name}(").unwrap();
        writeln!(out, "{inner}{state_line}").unwrap();
        writeln!(out, "{inner}{action_line}").unwrap();
        if let Some(style) = &style {
            if !style.modifier.is_empty() {
                writeln!(out, "{inner}modifier = Modifier{},", style.modifier).unwrap();
            }
        }
        if let Some(enabled) = enabled_expr.as_deref() {
            writeln!(out, "{inner}enabled = {enabled},").unwrap();
        }
        writeln!(out, "{pad})").unwrap();
        Ok(out)
    }
}

/// The `dispatch(...)` a `HostCheckbox`'s `onToggle` runs (UI29-2 §2.1.1).
///
/// The payload follows the target emit's declared parameter, the same rule
/// `HostButton` uses inside a `For`:
///
/// | target emit             | dispatched                         |
/// |-------------------------|------------------------------------|
/// | `onX ;`                 | `Event.X`                          |
/// | `onX ( index : number )`| `Event.X(i)`, the `For`'s row index |
/// | anything else           | `Event.X(<new checked>)`           |
///
/// The index form is what a list of checkboxes needs: the toggle alone cannot
/// say which row changed. Returns the dispatch and whether it reads
/// `new_checked`, so the caller can leave the lambda parameter unnamed.
fn checkbox_toggle_dispatch(
    emit_name: &str,
    emits: &[EmitDecl],
    component_name: &str,
    for_payload: Option<ForPayloadScope<'_>>,
    new_checked: &str,
) -> Result<(String, bool), PipelineEmitError> {
    let case = pascalize(&strip_on_prefix(emit_name));
    validate_safe_identifier(&case).map_err(PipelineEmitError::UnsafeEmitName)?;
    let params = emits
        .iter()
        .find(|e| e.name == emit_name)
        .map(|e| e.params.as_slice())
        .unwrap_or(&[]);
    Ok(match params {
        [] => (format!("dispatch({component_name}Event.{case})"), false),
        [param] if param.r#type == EmitPayloadType::Number => {
            // Same as a HostButton with this emit: outside a `For` there is
            // no row, and the marker keeps the gap visible in the output.
            let index = for_payload
                .and_then(|scope| scope.index)
                .unwrap_or("/* TODO: payload */");
            (format!("dispatch({component_name}Event.{case}({index}))"), false)
        }
        _ => (format!("dispatch({component_name}Event.{case}({new_checked}))"), true),
    })
}

fn emit_host_radio(
    node: &LayoutNode,
    depth: usize,
    component_name: &str,
    emits: &[EmitDecl],
    part_styles: &PartStyleMap,
    text_ctx: Option<&TextStyleCtx>,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let chain_indent = (depth + 2) * 4;
    let inherited_color = text_ctx.and_then(|t| t.color.as_deref());
    let style = compose_style_for_node(node, part_styles, None, chain_indent, inherited_color);
    let inherited_text = text_ctx.cloned().unwrap_or_default();
    let label_text = match &style {
        Some(s) => cell_text_style(&inherited_text, s),
        None => inherited_text,
    };
    let checked_expr = bool_prop_expr(node, "checked", "false")?;
    let enabled_expr = disabled_prop_enabled_expr(node)?;
    let value_expr = text_prop_expr(node, "value")?.unwrap_or_else(|| "\"\"".to_string());

    let on_select = if let Some(emit_name) = find_emit_ref_prop(node, "onSelect") {
        let case = pascalize(&strip_on_prefix(emit_name));
        validate_safe_identifier(&case).map_err(PipelineEmitError::UnsafeEmitName)?;
        let arity = emits
            .iter()
            .find(|e| e.name == *emit_name)
            .map(|e| e.params.len())
            .unwrap_or(0);
        if arity == 0 {
            format!("dispatch({component_name}Event.{case})")
        } else {
            format!("dispatch({component_name}Event.{case}({value_expr}))")
        }
    } else {
        "/* no onSelect bound */".to_string()
    };

    let mut radio_lines = Vec::new();
    radio_lines.push(format!("{inner}RadioButton("));
    radio_lines.push(format!("{inner}    selected = {checked_expr},"));
    radio_lines.push(format!("{inner}    onClick = {{ {on_select} }},"));
    if let Some(enabled) = enabled_expr.as_deref() {
        radio_lines.push(format!("{inner}    enabled = {enabled},"));
    }
    radio_lines.push(format!("{inner})"));

    if let Some(label) = text_prop_expr(node, "label")? {
        let mut out = String::new();
        if let Some(style) = &style {
            if !style.modifier.is_empty() {
                writeln!(out, "{pad}Row(").unwrap();
                writeln!(out, "{inner}modifier = Modifier{},", style.modifier).unwrap();
                // The label sits beside the control's centre, as an inline
                // `<label>` does on the web -- not at the top of Material's
                // 48dp touch target (Engram's leech-action radios).
                writeln!(out, "{inner}verticalAlignment = Alignment.CenterVertically,").unwrap();
                writeln!(out, "{pad}) {{").unwrap();
            } else {
                writeln!(out, "{pad}Row(modifier = Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {{").unwrap();
            }
        } else {
            writeln!(out, "{pad}Row(modifier = Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {{").unwrap();
        }
        for line in radio_lines {
            writeln!(out, "{line}").unwrap();
        }
        writeln!(out, "{inner}{}", text_call(&label, Some(&label_text), None)).unwrap();
        writeln!(out, "{pad}}}").unwrap();
        Ok(out)
    } else {
        let mut out = String::new();
        writeln!(out, "{pad}RadioButton(").unwrap();
        writeln!(out, "{inner}selected = {checked_expr},").unwrap();
        writeln!(out, "{inner}onClick = {{ {on_select} }},").unwrap();
        if let Some(style) = &style {
            if !style.modifier.is_empty() {
                writeln!(out, "{inner}modifier = Modifier{},", style.modifier).unwrap();
            }
        }
        if let Some(enabled) = enabled_expr.as_deref() {
            writeln!(out, "{inner}enabled = {enabled},").unwrap();
        }
        writeln!(out, "{pad})").unwrap();
        Ok(out)
    }
}

/// Lower `HostSlider` to Compose Material's native adjustable range control.
///
/// Compose models slider values as `Float`, while Mosaic's portable `number`
/// payload is a `Double`. The generated boundary converts in both directions:
/// controlled slot/literal values become floats for the widget, and change or
/// commit callbacks dispatch doubles back to the Rust engine. A positive
/// Mosaic `step` becomes Compose's count of discrete interior stops; `step: 0`
/// deliberately leaves the slider continuous.
fn emit_host_slider(
    node: &LayoutNode,
    depth: usize,
    component_name: &str,
    emits: &[EmitDecl],
    part_styles: &PartStyleMap,
    text_ctx: Option<&TextStyleCtx>,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let chain_indent = (depth + 2) * 4;
    let inherited_color = text_ctx.and_then(|t| t.color.as_deref());
    let style = compose_style_for_node(node, part_styles, None, chain_indent, inherited_color);

    let number_expr = |name: &str, default: &str| -> Result<String, PipelineEmitError> {
        match find_prop_value(node, name) {
            Some(LayoutPropValue::SlotRef(slot)) => {
                let camel = to_camel_case_first_lower(slot);
                validate_safe_identifier(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
                Ok(camel)
            }
            Some(LayoutPropValue::Number(number)) => Ok(number.to_string()),
            Some(LayoutPropValue::Expr(expr)) => Ok(expr.clone()),
            _ => Ok(default.to_string()),
        }
    };

    let value_expr = number_expr("value", "0.0")?;
    let min_expr = number_expr("min", "0.0")?;
    let max_expr = number_expr("max", "100.0")?;

    let on_value_change = if let Some(emit_name) = find_emit_ref_prop(node, "onChange") {
        let case = pascalize(&strip_on_prefix(emit_name));
        validate_safe_identifier(&case).map_err(PipelineEmitError::UnsafeEmitName)?;
        let arity = emits
            .iter()
            .find(|emit| emit.name == *emit_name)
            .map(|emit| emit.params.len())
            .unwrap_or(0);
        if arity == 0 {
            format!("dispatch({component_name}Event.{case})")
        } else {
            format!("dispatch({component_name}Event.{case}(value))")
        }
    } else {
        String::new()
    };

    let on_commit = find_emit_ref_prop(node, "onCommit")
        .map(|emit_name| {
            let case = pascalize(&strip_on_prefix(emit_name));
            validate_safe_identifier(&case).map_err(PipelineEmitError::UnsafeEmitName)?;
            let arity = emits
                .iter()
                .find(|emit| emit.name == emit_name)
                .map(|emit| emit.params.len())
                .unwrap_or(0);
            if arity == 0 {
                Ok(format!("dispatch({component_name}Event.{case})"))
            } else {
                Ok(format!("dispatch({component_name}Event.{case}(value))"))
            }
        })
        .transpose()?;
    let accessibility_label = text_prop_expr(node, "a11y-label")?;

    let steps = match find_prop_value(node, "step") {
        Some(LayoutPropValue::Number(step)) if *step == 0.0 => "0".to_string(),
        Some(LayoutPropValue::Number(step)) if *step > 0.0 => {
            let range = match (find_prop_value(node, "min"), find_prop_value(node, "max")) {
                (Some(LayoutPropValue::Number(min)), Some(LayoutPropValue::Number(max))) => {
                    max - min
                }
                _ => 100.0,
            };
            ((range / step).round() as i64 - 1).max(0).to_string()
        }
        Some(LayoutPropValue::Number(_)) => "0".to_string(),
        Some(LayoutPropValue::SlotRef(_) | LayoutPropValue::Expr(_)) => {
            let step_expr = number_expr("step", "1.0")?;
            format!(
                "if (({step_expr}).toDouble() > 0.0) (((({max_expr}).toDouble() - ({min_expr}).toDouble()) / ({step_expr}).toDouble()).roundToInt() - 1).coerceAtLeast(0) else 0"
            )
        }
        _ => "99".to_string(),
    };

    let mut out = String::new();
    writeln!(out, "{pad}_mosaicHostSlider(").unwrap();
    writeln!(out, "{inner}value = ({value_expr}).toDouble(),").unwrap();
    if !on_value_change.is_empty() {
        writeln!(
            out,
            "{inner}onValueChange = {{ value -> {on_value_change} }},"
        )
        .unwrap();
    }
    if let Some(on_commit) = on_commit {
        writeln!(
            out,
            "{inner}onValueChangeFinished = {{ value -> {on_commit} }},"
        )
        .unwrap();
    }
    let style_modifier = style
        .as_ref()
        .map(|style| style.modifier.as_str())
        .unwrap_or_default();
    if let Some(label) = accessibility_label {
        writeln!(
            out,
            "{inner}modifier = Modifier{style_modifier}.semantics {{ contentDescription = {label} }},"
        )
        .unwrap();
    } else if !style_modifier.is_empty() {
        writeln!(out, "{inner}modifier = Modifier{style_modifier},").unwrap();
    }
    if let Some(enabled) = disabled_prop_enabled_expr(node)? {
        writeln!(out, "{inner}enabled = {enabled},").unwrap();
    } else {
        writeln!(out, "{inner}enabled = true,").unwrap();
    }
    writeln!(
        out,
        "{inner}valueRange = ({min_expr}).toFloat()..({max_expr}).toFloat(),"
    )
    .unwrap();
    writeln!(out, "{inner}steps = {steps},").unwrap();
    writeln!(out, "{pad})").unwrap();
    Ok(out)
}

/// Lower `HostProgressRing` to Jetpack Compose's native
/// `CircularProgressIndicator` in its determinate form (`progress:
/// Float`) — the real accessible progress semantics and native visuals
/// a `Box`+`Box` CSS conic-gradient trick can't provide (#13176). The
/// same widget already renders indeterminate (no `progress:` argument)
/// for `Icon(glyph: "spinner")` (see `_mosaicIcon` in the emitted
/// preamble); the determinate form is the identical widget with an
/// explicit `progress:` argument.
///
/// Unlike `HostSlider`, `HostProgressRing` is display-only (no
/// `onChange`/`onCommit`), so this reuses `compose_style_for_node` for
/// sizing (the same `.width()`/`.height()` `Modifier` chain every other
/// primitive's part-style lookup already resolves) and `text_prop_expr`
/// for `a11y-label`, mirroring `HostSlider`'s own `.semantics {
/// contentDescription = ... }` accessibility pattern exactly.
///
/// `value` is required and supports the same `Number`/`SlotRef`/`Expr`
/// three-way binding every other numeric prop has — unlike `Path`'s
/// geometry props, this MUST support live binding, since the entire
/// point is rendering a live `ring-percent-value`. Mosaic's `value` is
/// a 0..100 percent; Compose's `progress` is a 0f..1f `Float`, so this
/// divides by 100f in the generated Kotlin.
///
/// Verified against the real toolchain before writing this function: a
/// `gradle compileKotlin` build (JetBrains Compose Multiplatform
/// Desktop, `org.jetbrains.compose` 1.6.11 — the version this repo
/// pins) with both a literal `progress = (42).toFloat() / 100f` and a
/// bound `progress = (ringPercentValue).toFloat() / 100f` compiled
/// cleanly with no deprecation warning, confirming the plain-`Float`
/// determinate overload (not the newer `progress: () -> Float` lambda
/// form) is what this repo's pinned Compose Material1 version expects.
fn emit_host_progress_ring(
    node: &LayoutNode,
    depth: usize,
    part_styles: &PartStyleMap,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let chain_indent = (depth + 2) * 4;

    let value_expr = required_progress_ring_value(node)?;
    let style = compose_style_for_node(node, part_styles, None, chain_indent, None);
    let style_modifier = style
        .as_ref()
        .map(|style| style.modifier.as_str())
        .unwrap_or_default();
    let accessibility_label = text_prop_expr(node, "a11y-label")?;

    let mut out = String::new();
    writeln!(out, "{pad}CircularProgressIndicator(").unwrap();
    writeln!(out, "{inner}progress = ({value_expr}).toFloat() / 100f,").unwrap();
    if let Some(label) = accessibility_label {
        writeln!(
            out,
            "{inner}modifier = Modifier{style_modifier}.semantics {{ contentDescription = {label} }},"
        )
        .unwrap();
    } else if !style_modifier.is_empty() {
        writeln!(out, "{inner}modifier = Modifier{style_modifier},").unwrap();
    }
    writeln!(out, "{pad})").unwrap();
    Ok(out)
}

/// Read the required `value` prop's `Number`/`SlotRef`/`Expr` three-way
/// binding — a missing prop is a clear compile error, not a silent
/// default (unlike `HostSlider`'s optional `min`/`max`/`step`, which
/// fall back to a sensible default when absent).
fn required_progress_ring_value(node: &LayoutNode) -> Result<String, PipelineEmitError> {
    match find_prop_value(node, "value") {
        Some(LayoutPropValue::SlotRef(slot)) => {
            let camel = to_camel_case_first_lower(slot);
            validate_safe_identifier(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
            Ok(camel)
        }
        Some(LayoutPropValue::Number(number)) => Ok(number.to_string()),
        Some(LayoutPropValue::Expr(expr)) => Ok(expr.clone()),
        _ => Err(PipelineEmitError::UnknownPrimitive(
            "HostProgressRing missing required prop 'value:'".to_string(),
        )),
    }
}

fn emit_host_number_input(
    node: &LayoutNode,
    depth: usize,
    component_name: &str,
    emits: &[EmitDecl],
    part_styles: &PartStyleMap,
    text_ctx: Option<&TextStyleCtx>,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let chain_indent = (depth + 2) * 4;
    let inherited_color = text_ctx.and_then(|t| t.color.as_deref());
    let style = compose_style_for_node(node, part_styles, None, chain_indent, inherited_color);
    let inherited_text = text_ctx.cloned().unwrap_or_default();
    let input_text = match &style {
        Some(s) => cell_text_style(&inherited_text, s),
        None => inherited_text,
    };

    let value_expr = match find_prop_value(node, "value") {
        Some(LayoutPropValue::SlotRef(slot)) => {
            let camel = to_camel_case_first_lower(slot);
            validate_safe_identifier(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
            camel
        }
        Some(LayoutPropValue::Number(n)) => n.to_string(),
        Some(LayoutPropValue::Expr(expr)) => expr.clone(),
        _ => "0.0".to_string(),
    };
    // `placeholder` is not lowered, by decision (UI29 §2, EM-14): the text
    // below is always `value_expr.toString()`, so the field is never empty
    // and a placeholder could never show. If the field ever gains an empty
    // state (a nullable value), lower it as `emit_host_input` does.

    let on_value_change = if let Some(emit_name) = find_emit_ref_prop(node, "onChange") {
        let case = pascalize(&strip_on_prefix(emit_name));
        validate_safe_identifier(&case).map_err(PipelineEmitError::UnsafeEmitName)?;
        let arity = emits
            .iter()
            .find(|e| e.name == *emit_name)
            .map(|e| e.params.len())
            .unwrap_or(0);
        if arity == 0 {
            format!("dispatch({component_name}Event.{case})")
        } else {
            format!("dispatch({component_name}Event.{case}(v.toDoubleOrNull() ?: 0.0))")
        }
    } else {
        "/* no onChange bound */".to_string()
    };

    // `BasicTextField`, as `HostInput` is, not Material's `TextField`. The
    // Material field enforces a 280x56dp minimum and paints its own filled
    // container inside the part's border: Engram's Deck options drew every
    // number field twice as tall as its text fields, and five of them in one
    // Row overflowed the panel and drew their labels over each other. The
    // part's style now owns the box, exactly as it does for a text field, and
    // the width decisions (`fillMaxWidth()` / a Row weight) are the same ones.
    let mut out = String::new();
    writeln!(out, "{pad}BasicTextField(").unwrap();
    writeln!(out, "{inner}value = {value_expr}.toString(),").unwrap();
    writeln!(out, "{inner}onValueChange = {{ v -> {on_value_change} }},").unwrap();
    let fills = node
        .part_name
        .as_deref()
        .is_some_and(|part| part_styles.fills_width(part));
    let row_weight = node
        .part_name
        .as_deref()
        .and_then(|part| part_styles.leaf_row_weight(part));
    if let Some(modifier) = host_control_modifier_expr_filling(node, style.as_ref(), fills, row_weight) {
        writeln!(out, "{inner}modifier = {modifier},").unwrap();
    }
    if let Some(text_style) = input_text.text_style_expr() {
        writeln!(out, "{inner}textStyle = {text_style},").unwrap();
    }
    writeln!(out, "{inner}singleLine = true,").unwrap();
    writeln!(
        out,
        "{inner}keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),"
    )
    .unwrap();
    if let Some(enabled) = disabled_prop_enabled_expr(node)? {
        writeln!(out, "{inner}enabled = {enabled},").unwrap();
    }
    writeln!(out, "{pad})").unwrap();
    Ok(out)
}

/// Lower `HostTooltip` to Compose Foundation's cross-platform tooltip box.
///
/// `BasicTooltipBox` owns the platform input policy, overlay, focus transfer, and
/// dismissal behavior. The generated position provider prefers the space below
/// the target, falls back above it, and clamps the popup to the native window.
/// The wrapper also exposes the plain-text message in the semantics tree so the
/// annotation is available to assistive technology without app-owned glue.
#[allow(clippy::too_many_arguments)]
fn emit_host_tooltip(
    node: &LayoutNode,
    depth: usize,
    component_name: &str,
    emits: &[EmitDecl],
    part_styles: &PartStyleMap,
    table_ctx: Option<&TableContext>,
    text_ctx: Option<&TextStyleCtx>,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    let inner = "    ".repeat(depth + 1);
    let tooltip_inner = "    ".repeat(depth + 2);
    let message = text_prop_expr(node, "text")?.unwrap_or_else(|| "\"\"".to_string());
    let mut out = String::new();

    writeln!(out, "{pad}BasicTooltipBox(").unwrap();
    writeln!(
        out,
        "{inner}positionProvider = object : PopupPositionProvider {{"
    )
    .unwrap();
    writeln!(out, "{tooltip_inner}override fun calculatePosition(").unwrap();
    writeln!(out, "{tooltip_inner}    anchorBounds: IntRect,").unwrap();
    writeln!(out, "{tooltip_inner}    windowSize: IntSize,").unwrap();
    writeln!(out, "{tooltip_inner}    layoutDirection: LayoutDirection,").unwrap();
    writeln!(out, "{tooltip_inner}    popupContentSize: IntSize,").unwrap();
    writeln!(out, "{tooltip_inner}): IntOffset {{").unwrap();
    writeln!(
        out,
        "{tooltip_inner}    val maxX = maxOf(0, windowSize.width - popupContentSize.width)"
    )
    .unwrap();
    writeln!(out, "{tooltip_inner}    val preferredX = if (layoutDirection == LayoutDirection.Ltr) anchorBounds.left else anchorBounds.right - popupContentSize.width").unwrap();
    writeln!(out, "{tooltip_inner}    val below = anchorBounds.bottom").unwrap();
    writeln!(
        out,
        "{tooltip_inner}    val above = anchorBounds.top - popupContentSize.height"
    )
    .unwrap();
    writeln!(out, "{tooltip_inner}    return IntOffset(").unwrap();
    writeln!(
        out,
        "{tooltip_inner}        x = preferredX.coerceIn(0, maxX),"
    )
    .unwrap();
    writeln!(out, "{tooltip_inner}        y = if (below + popupContentSize.height <= windowSize.height) below else maxOf(0, above),").unwrap();
    writeln!(out, "{tooltip_inner}    )").unwrap();
    writeln!(out, "{tooltip_inner}}}").unwrap();
    writeln!(out, "{inner}}},").unwrap();
    writeln!(out, "{inner}tooltip = {{").unwrap();
    writeln!(out, "{tooltip_inner}Surface(elevation = 4.dp) {{").unwrap();
    writeln!(
        out,
        "{tooltip_inner}    Text(text = {message}, modifier = Modifier.padding(8.dp))"
    )
    .unwrap();
    writeln!(out, "{tooltip_inner}}}").unwrap();
    writeln!(out, "{inner}}},").unwrap();
    writeln!(
        out,
        "{inner}state = rememberBasicTooltipState(isPersistent = false),"
    )
    .unwrap();
    writeln!(out, "{inner}modifier = Modifier.semantics(mergeDescendants = true) {{ contentDescription = {message} }},").unwrap();
    writeln!(out, "{inner}focusable = true,").unwrap();
    writeln!(out, "{pad}) {{").unwrap();
    out.push_str(&emit_children_compose(
        &node.children,
        depth + 1,
        component_name,
        emits,
        part_styles,
        table_ctx,
        text_ctx,
        for_payload,
        None,
        false,
    )?);
    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

// =====================================================================
// Type lowerings
// =====================================================================

fn slot_type_to_kotlin(t: &SlotType) -> String {
    match t {
        SlotType::Text => "String".to_string(),
        // A one-of value is a name from a closed set, carried as a string.
        // Lowering it to a native enum is UI49 open question 2.
        SlotType::OneOf(_) => "String".to_string(),
        SlotType::Number => "Double".to_string(),
        SlotType::Bool => "Boolean".to_string(),
        SlotType::Image => "String".to_string(),
        SlotType::Color => "String".to_string(),
        SlotType::Node => "@Composable () -> Unit".to_string(),
        SlotType::List(inner) => format!("List<{}>", list_inner_to_kotlin(inner)),
        SlotType::Component(name) => {
            // Same defence in depth as in `from_pipeline` — the
            // upstream grammar should already constrain component
            // names, but re-validate here in case we ever interpolate
            // a hostile name into a Kotlin type position.  On
            // failure, return a Kotlin type that won't compile so
            // the issue surfaces loudly at the next layer rather than
            // silently producing injected code.
            if validate_safe_identifier(name).is_ok() {
                name.clone()
            } else {
                "/*UNSAFE_COMPONENT_NAME*/Any".to_string()
            }
        }
    }
}

fn kotlin_slot_default(slot: &SlotDecl) -> Option<String> {
    match slot.default.as_ref()? {
        SlotDefault::Text(value) => Some(format!("\"{}\"", escape_kotlin_string(value))),
        SlotDefault::Number(value) if value.is_finite() => {
            let text = value.to_string();
            Some(
                if text.contains('.') || text.contains('e') || text.contains('E') {
                    text
                } else {
                    format!("{text}.0")
                },
            )
        }
        SlotDefault::Number(_) => Some("0.0".to_string()),
        SlotDefault::Bool(value) => Some(value.to_string()),
    }
}

fn emit_host_surface_compose(node: &LayoutNode, depth: usize) -> Result<String, PipelineEmitError> {
    let pad = "    ".repeat(depth);
    if let Some(LayoutPropValue::SlotRef(slot)) = find_prop_value(node, "content") {
        let field = to_camel_case_first_lower(slot);
        validate_safe_identifier(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
        Ok(format!("{pad}{field}()\n"))
    } else {
        Ok(format!("{pad}Box {{ }}\n"))
    }
}

fn list_inner_to_kotlin(t: &ListInnerType) -> String {
    match t {
        ListInnerType::Text => "String".to_string(),
        ListInnerType::Number => "Double".to_string(),
        ListInnerType::Bool => "Boolean".to_string(),
        ListInnerType::Image => "String".to_string(),
        ListInnerType::Color => "String".to_string(),
        ListInnerType::Node => "Any".to_string(),
        ListInnerType::Component(name) => {
            if validate_safe_identifier(name).is_ok() {
                name.clone()
            } else {
                "/*UNSAFE_COMPONENT_NAME*/Any".to_string()
            }
        }
        ListInnerType::List(inner) => format!("List<{}>", list_inner_to_kotlin(inner)),
    }
}

fn emit_payload_type_to_kotlin(t: &EmitPayloadType) -> String {
    match t {
        EmitPayloadType::Text => "String".to_string(),
        EmitPayloadType::Number => "Double".to_string(),
        EmitPayloadType::Bool => "Boolean".to_string(),
        EmitPayloadType::Color => "String".to_string(),
        EmitPayloadType::Component(name) => {
            if validate_safe_identifier(name).is_ok() {
                name.clone()
            } else {
                "/*UNSAFE_COMPONENT_NAME*/Any".to_string()
            }
        }
    }
}

// =====================================================================
// Helpers (identifier / case conversions, prop lookups)
// =====================================================================

fn find_prop_value<'a>(node: &'a LayoutNode, name: &str) -> Option<&'a LayoutPropValue> {
    node.props
        .iter()
        .find(|p| p.name == name)
        .map(|p: &LayoutProp| &p.value)
}

fn find_slot_ref_prop<'a>(node: &'a LayoutNode, name: &str) -> Option<&'a str> {
    match find_prop_value(node, name)? {
        LayoutPropValue::SlotRef(s) => Some(s.as_str()),
        _ => None,
    }
}

fn find_emit_ref_prop<'a>(node: &'a LayoutNode, name: &str) -> Option<&'a str> {
    match find_prop_value(node, name)? {
        LayoutPropValue::EmitRef(s) => Some(s.as_str()),
        _ => None,
    }
}

fn text_prop_expr(node: &LayoutNode, name: &str) -> Result<Option<String>, PipelineEmitError> {
    match find_prop_value(node, name) {
        Some(LayoutPropValue::String(s)) => Ok(Some(format!("\"{}\"", escape_kotlin_string(s)))),
        Some(LayoutPropValue::SlotRef(slot)) => {
            let camel = to_camel_case_first_lower(slot);
            validate_safe_identifier(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
            Ok(Some(camel))
        }
        Some(LayoutPropValue::Keyword(binding)) => {
            let camel = to_camel_case_first_lower(binding);
            validate_safe_identifier(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
            Ok(Some(camel))
        }
        Some(LayoutPropValue::Expr(expr)) => Ok(Some(expr.clone())),
        _ => Ok(None),
    }
}

fn bool_prop_expr(
    node: &LayoutNode,
    name: &str,
    default: &str,
) -> Result<String, PipelineEmitError> {
    match find_prop_value(node, name) {
        Some(LayoutPropValue::Keyword(k)) if k == "true" || k == "false" => Ok(k.clone()),
        Some(LayoutPropValue::SlotRef(slot)) => {
            let camel = to_camel_case_first_lower(slot);
            validate_safe_identifier(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
            Ok(format!("_mosaicTruthy({camel})"))
        }
        Some(LayoutPropValue::Expr(expr)) => Ok(format!("_mosaicTruthy({expr})")),
        _ => Ok(default.to_string()),
    }
}

fn disabled_prop_enabled_expr(node: &LayoutNode) -> Result<Option<String>, PipelineEmitError> {
    match find_prop_value(node, "disabled") {
        Some(LayoutPropValue::Keyword(k)) if k == "true" => Ok(Some("false".to_string())),
        Some(LayoutPropValue::Keyword(k)) if k == "false" => Ok(Some("true".to_string())),
        Some(LayoutPropValue::SlotRef(slot)) => {
            let camel = to_camel_case_first_lower(slot);
            validate_safe_identifier(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
            Ok(Some(format!("!_mosaicTruthy({camel})")))
        }
        Some(LayoutPropValue::Expr(expr)) => Ok(Some(format!("!_mosaicTruthy({expr})"))),
        _ => Ok(None),
    }
}

/// `onFooBar` → `FooBar`.  Strip the leading `on` if and only if it
/// is followed by an upper-cased letter (so `online` stays `online`).
fn strip_on_prefix(s: &str) -> String {
    if let Some(rest) = s.strip_prefix("on") {
        if rest
            .chars()
            .next()
            .map(|c| c.is_ascii_uppercase())
            .unwrap_or(false)
        {
            return rest.to_string();
        }
    }
    s.to_string()
}

/// `formula-change` → `FormulaChange`.  PascalCase from kebab-case.
fn pascalize(s: &str) -> String {
    let mut out = String::new();
    let mut upper = true;
    for c in s.chars() {
        if c == '-' || c == '_' {
            upper = true;
        } else if upper {
            out.extend(c.to_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// `read-only` → `readOnly`.  camelCase from kebab-case.
fn to_camel_case_first_lower(s: &str) -> String {
    let mut out = String::new();
    let mut upper = false;
    for (i, c) in s.chars().enumerate() {
        if c == '-' || c == '_' {
            upper = true;
        } else if upper {
            out.extend(c.to_uppercase());
            upper = false;
        } else if i == 0 {
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Defence-in-depth: reject anything that wouldn't survive being
/// interpolated into a Kotlin identifier position.
fn validate_safe_identifier(s: &str) -> Result<(), String> {
    if s.is_empty() {
        return Err(s.to_string());
    }
    let mut chars = s.chars();
    let first = chars.next().unwrap();
    if !(first.is_ascii_alphabetic() || first == '_') {
        return Err(s.to_string());
    }
    for c in chars {
        if !(c.is_ascii_alphanumeric() || c == '_') {
            return Err(s.to_string());
        }
    }
    Ok(())
}

// =====================================================================
// Expression string literals: neutralise string-template interpolation
// =====================================================================

/// Escape every `$` that sits inside a quoted string literal of an
/// `Expr`'s reconstructed source text (#15464).
///
/// `moslayout-compiler` rebuilds an `Expr` from its tokens and re-quotes
/// each STRING token, escaping `"`, `\`, `\n`, `\r` and `\t`. That is
/// enough for Swift, JavaScript and C#, but Kotlin expands `$name` and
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
/// hand-built IR could, and Kotlin's `'\$'` is a valid char
/// escape, so the rewrite is harmless there.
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

/// Escape a Rust string into a Kotlin single-line string literal.
///
/// Beyond the obvious `\` and `"`, this also escapes:
///
/// - `$` — Kotlin's string interpolation sigil.  An unescaped `$` in
///   a literal expression (e.g. `"$dispatch"`) reads the named
///   variable from lexical scope.  Inside our `@Composable` function
///   the `dispatch` lambda *is* in scope, so a `.mll` literal
///   containing `"$dispatch"` would silently dereference it.  Escape
///   to `\$`.
/// - `\n`, `\r`, `\t` — newlines and tabs.  Without escaping, a
///   literal newline in the source would break out of the
///   single-line `"..."` literal.
///
/// Triple-quoted (raw) Kotlin strings are not emitted by this
/// crate, so we don't have to model their separate escape rules.
fn escape_kotlin_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '$' => out.push_str("\\$"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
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
    use mosmodel_compiler::EmitParam;
    use mosstyle_compiler::{PartStyle, StateStyle, StyleDef, StyleProp};

    fn empty_style(name: &str) -> StyleDef {
        StyleDef {
            component_name: name.to_string(),
            parts: Vec::new(),
        }
    }

    /// `Column { If ( when: <expr> ) { Text("yes") } }`, for #15464.
    fn dollar_if_tree(when: &str) -> LayoutNode {
        let text = node(
            "Text",
            vec![LayoutProp {
                name: "content".to_string(),
                value: LayoutPropValue::String("yes".to_string()),
            }],
            vec![],
        );
        let if_node = node(
            "If",
            vec![LayoutProp {
                name: "when".to_string(),
                value: LayoutPropValue::Expr(when.to_string()),
            }],
            vec![text],
        );
        node("Column", vec![], vec![if_node])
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

    // ── Style-fixture builders (UI34 Compose part-style inlining) ──────
    fn sprop(name: &str, value: &str) -> StyleProp {
        StyleProp {
            name: name.to_string(),
            value: value.to_string(),
        }
    }

    fn part(name: &str, base: Vec<StyleProp>, states: Vec<StateStyle>) -> PartStyle {
        PartStyle {
            name: name.to_string(),
            base,
            transitions: vec![],
            states,
        }
    }

    fn state(name: &str, props: Vec<StyleProp>) -> StateStyle {
        StateStyle {
            slot: None,
            slot_is_bool: false,
            state: name.to_string(),
            transitions: vec![],
            props,
        }
    }

    fn style_def(name: &str, parts: Vec<PartStyle>) -> StyleDef {
        StyleDef {
            component_name: name.to_string(),
            parts,
        }
    }

    /// A `LayoutNode` carrying a `part_name` and props.
    fn styled_node(
        tag: &str,
        part: &str,
        props: Vec<LayoutProp>,
        children: Vec<LayoutNode>,
    ) -> LayoutNode {
        LayoutNode {
            tag: tag.to_string(),
            part_name: Some(part.to_string()),
            props,
            children,
        }
    }

    /// Prop helpers for the state-when predicate + content bindings.
    fn expr_prop(name: &str, text: &str) -> LayoutProp {
        LayoutProp {
            name: name.to_string(),
            value: LayoutPropValue::Expr(text.to_string()),
        }
    }
    fn slot_prop(name: &str, slot: &str) -> LayoutProp {
        LayoutProp {
            name: name.to_string(),
            value: LayoutPropValue::SlotRef(slot.to_string()),
        }
    }

    /// Build the canonical VisiCalc-shaped Grid fixture: a HostTable
    /// `[sheet]` → HostTableColGroup (For/Col over `column-widths`) →
    /// HostTableHead (Row → For → Box `[header-cell]` → Text) →
    /// HostTableBody (For rows → Row → For cells → Box `[cell]` with
    /// `state-when-selected` / `state-when-editing` predicates → If/Else).
    /// Returns the `(component, layout, style)` triple the tests run
    /// through `from_pipeline`.
    #[test]
    fn font_bindings_preserve_fallbacks_and_inherit_through_tables() {
        let m = component("Scaled", vec![slot("text-size", SlotType::Number, false)], vec![]);
        let leaf = |tag: &str| styled_node(tag, "leaf", vec![slot_prop("font-size", "text-size")], vec![]);
        let l = layout("Scaled", node("Column", vec![], vec![
            leaf("Text"), leaf("HostInput"), leaf("HostButton"),
            styled_node("HostTable", "leaf", vec![slot_prop("font-size", "text-size")], vec![
                node("HostTableBody", vec![], vec![node("Row", vec![], vec![
                    node("Box", vec![], vec![node("Text", vec![], vec![]), node("HostInput", vec![], vec![])])
                ])])
            ])
        ]));
        let style = style_def("Scaled", vec![part("leaf", vec![sprop("font-size", "13px")], vec![])]);
        let out = from_pipeline(&m, &l, &style).unwrap().output;
        assert!(out.contains("import androidx.compose.ui.unit.TextUnit"));
        assert_eq!(out.matches("value.isFinite() && value > 0f").count(), 5, "{out}");
        assert_eq!(out.matches("else 13.sp").count(), 5, "{out}");
        assert!(out.contains("textStyle = TextStyle(fontSize = (textSize as? Number)"), "{out}");
        // Root HostTable uses the section-splitting path, which must preserve
        // the same bound inherited context as a nested table.
        let root_table = l.root.children.last().unwrap().clone();
        let root = from_pipeline(&m, &layout("Scaled", root_table), &style).unwrap().output;
        assert_eq!(root.matches("else 13.sp").count(), 2, "{root}");
    }

    #[test]
    fn typography_rejects_unsupported_values_and_placements() {
        let m = component("Scaled", vec![], vec![]);
        let style = style_def("Scaled", vec![]);
        for value in [LayoutPropValue::Number(0.0), LayoutPropValue::Number(-1.0),
            LayoutPropValue::Number(f64::INFINITY), LayoutPropValue::Number(1e100), LayoutPropValue::Number(1e-100),
            LayoutPropValue::String("large".into()), LayoutPropValue::Expr("size * 2".into()),
            LayoutPropValue::SlotRef("bad;code".into())] {
            let l = layout("Scaled", node("Text", vec![LayoutProp { name: "font-size".into(), value }], vec![]));
            assert!(matches!(from_pipeline(&m, &l, &style), Err(PipelineEmitError::InvalidTypography(_))));
        }
        let prop = LayoutProp { name: "font-size".into(), value: LayoutPropValue::Number(19.5) };
        let l = layout("Scaled", node("Text", vec![prop.clone()], vec![]));
        assert!(from_pipeline(&m, &l, &style).unwrap().output.contains("fontSize = (19.5).toFloat().sp"));
        let l = layout("Scaled", node("Box", vec![prop], vec![]));
        assert!(matches!(from_pipeline(&m, &l, &style), Err(PipelineEmitError::InvalidTypography(_))));
    }

    /// A `Text` wears its part's box: padding, background, rounded corners,
    /// size and border reach its modifier, after any width decision (as a
    /// container's UI59 floor comes first) and before its semantics. Before,
    /// only the text style did, so Calendar's today badge -- a 21px amber
    /// pill -- was never drawn, and the drop reporter did not say so.
    #[test]
    fn text_wears_its_parts_box() {
        let m = component("Month", vec![], vec![]);
        let text = |part: &str, props: Vec<LayoutProp>| styled_node("Text", part, props, vec![]);
        let content = |value: &str| LayoutProp {
            name: "content".into(),
            value: LayoutPropValue::String(value.into()),
        };
        let heading = LayoutProp {
            name: "a11y-role".into(),
            value: LayoutPropValue::Keyword("heading".into()),
        };
        let l = layout(
            "Month",
            node(
                "Column",
                vec![],
                vec![
                    text("today", vec![content("24")]),
                    text("title", vec![content("January"), heading]),
                    styled_node("Row", "names", vec![], vec![text("chip", vec![content("Done")])]),
                ],
            ),
        );
        let style = style_def(
            "Month",
            vec![
                part(
                    "today",
                    vec![
                        sprop("width", "21"),
                        sprop("height", "21"),
                        sprop("border-radius", "20"),
                        sprop("background", "#eaa63f"),
                        sprop("color", "#1a1714"),
                    ],
                    vec![],
                ),
                part("title", vec![sprop("padding", "8")], vec![]),
                part(
                    "chip",
                    vec![sprop("padding", "4"), sprop("border-width", "1"), sprop("border-color", "#333333")],
                    vec![],
                ),
            ],
        );
        let out = from_pipeline(&m, &l, &style).unwrap().output;
        // The whole `Text(...)` call starting at `needle` (it may span lines).
        let call = |needle: &str| {
            let start = out.find(needle).unwrap_or_else(|| panic!("no {needle}:\n{out}"));
            // Each Text here is its section's last line, closed by `}`.
            let end = out[start..].find("\n}").map_or(out.len(), |i| start + i);
            out[start..end].to_string()
        };
        let today = call("Text(\"24\"");
        for piece in [".width(21.dp)", ".height(21.dp)", "0xFFEAA63F", "RoundedCornerShape(20.dp)"] {
            assert!(today.contains(piece), "{piece} in {today}\n{out}");
        }
        assert!(today.contains("color = Color(0xFF1A1714)"), "the text colour stays a Text arg: {today}");
        let title = call("Text(text = \"January\"");
        let padding = title.find(".padding(8.dp)").expect(&title);
        let semantics = title.find(".semantics { heading() }").expect(&title);
        assert!(padding < semantics, "the box comes before the semantics: {title}");
        // In a Row the UI59 floor comes first, then the box.
        let chip = call("Text(text = \"Done\"");
        let floor = chip.find(".wrapContentWidth(unbounded = true)").expect(&chip);
        assert!(floor < chip.find(".padding(4.dp)").expect(&chip), "{chip}");
        assert!(chip.contains(".border(1.dp, Color(0xFF333333))"), "{chip}");
    }

    /// A `Text` part's own `text-align` reaches the `Text` call as
    /// `textAlign`. In a Row the text already has its share's width; in a
    /// Column a centred or end-aligned text also fills, as the stretched
    /// flex item it is on the web. `start` never fills, a part used in a
    /// Row never fills, and a file with no aligned text has no import.
    #[test]
    fn text_align_reaches_text_and_centres_in_its_own_width() {
        let m = component("Month", vec![], vec![]);
        let text = |part: &str, value: &str| {
            styled_node(
                "Text",
                part,
                vec![LayoutProp {
                    name: "content".into(),
                    value: LayoutPropValue::String(value.into()),
                }],
                vec![],
            )
        };
        let l = layout(
            "Month",
            node(
                "Column",
                vec![],
                vec![
                    styled_node("Row", "names", vec![], vec![text("name-a", "Sun"), text("shared", "S")]),
                    text("title", "January"),
                    text("lead", "Left"),
                    text("shared", "S"),
                    text("plain", "Plain"),
                    text("badge", "21"),
                ],
            ),
        );
        let style = style_def(
            "Month",
            vec![
                part("name-a", vec![sprop("width", "\"14.2857%\""), sprop("text-align", "\"center\"")], vec![]),
                part("title", vec![sprop("text-align", "right")], vec![]),
                part("lead", vec![sprop("text-align", "left")], vec![]),
                part("shared", vec![sprop("text-align", "center")], vec![]),
                part("plain", vec![sprop("padding", "2")], vec![]),
                part("badge", vec![sprop("width", "21"), sprop("text-align", "center")], vec![]),
            ],
        );
        let out = from_pipeline(&m, &l, &style).unwrap().output;
        assert!(out.contains("import androidx.compose.ui.text.style.TextAlign"), "{out}");
        // A sized text centres inside its own width; it does not fill.
        assert!(out.contains(".width(21.dp), textAlign = TextAlign.Center)"), "{out}");
        assert!(!out.contains("fillMaxWidth()\n            .width(21.dp)"), "{out}");
        assert!(
            out.contains("Text(\"Sun\", modifier = Modifier.weight(0.142857f), textAlign = TextAlign.Center)"),
            "{out}"
        );
        assert!(
            out.contains("Text(\"January\", modifier = Modifier.fillMaxWidth(), textAlign = TextAlign.End)"),
            "{out}"
        );
        assert!(out.contains("Text(\"Left\", textAlign = TextAlign.Start)"), "{out}");
        // Shared: aligned in both places, filling in neither. It keeps its
        // UI59 width guard, which is decided per part, so in both places.
        assert!(!out.contains("fillMaxWidth(), textAlign = TextAlign.Center"), "shared: {out}");
        let guarded = "Text(\"S\", modifier = Modifier.wrapContentWidth(unbounded = true), textAlign = TextAlign.Center)";
        assert_eq!(out.matches(guarded).count(), 2, "{out}");
        assert!(out.contains("Text(text = \"Plain\", modifier = Modifier\n            .padding(2.dp))"), "{out}");

        let plain = style_def("Month", vec![part("plain", vec![sprop("padding", "2")], vec![])]);
        let out = from_pipeline(&m, &l, &plain).unwrap().output;
        assert!(!out.contains("TextAlign"), "{out}");
    }

    /// `width: 100%` on a leaf control fills its parent outside a RowScope,
    /// where `fillMaxWidth()` would take the whole Row before its siblings
    /// are measured. In a Row, a percentage width is a `weight` instead. A
    /// part used both in and out of a Row gets neither, and `max-width`
    /// keeps its own `widthIn(max).fillMaxWidth()` order.
    #[test]
    fn full_width_leaf_controls_fill_columns_and_share_rows() {
        let m = component("Form", vec![], vec![]);
        let input = |part: &str| styled_node("HostInput", part, vec![], vec![]);
        let l = layout(
            "Form",
            node(
                "Column",
                vec![],
                vec![
                    input("title-field"),
                    styled_node("HostButton", "wide-btn", vec![], vec![]),
                    input("capped-field"),
                    input("shared-field"),
                    node("Row", vec![], vec![input("row-field"), input("shared-field")]),
                    node(
                        "Row",
                        vec![],
                        vec![
                            input("row-capped-field"),
                            styled_node("HostButton", "half-btn", vec![], vec![]),
                        ],
                    ),
                    input("plain-field"),
                ],
            ),
        );
        let full = || sprop("width", "100%");
        let style = style_def(
            "Form",
            vec![
                part("title-field", vec![full()], vec![]),
                part("wide-btn", vec![full()], vec![]),
                part("capped-field", vec![full(), sprop("max-width", "400px")], vec![]),
                part("shared-field", vec![full()], vec![]),
                part("row-field", vec![full()], vec![]),
                part("row-capped-field", vec![full(), sprop("max-width", "400px")], vec![]),
                part("half-btn", vec![sprop("width", "50%")], vec![]),
                part("plain-field", vec![sprop("padding", "4px")], vec![]),
            ],
        );
        let out = from_pipeline(&m, &l, &style).unwrap().output;
        // The modifier expression that ends in this part's testTag.
        let modifier_of = |part: &str| {
            let tag = format!(".testTag(\"{part}\")");
            let end = out.find(&tag).unwrap_or_else(|| panic!("no {part}:\n{out}"));
            let start = out[..end].rfind("modifier = ").unwrap();
            out[start..end + tag.len()].to_string()
        };
        assert!(modifier_of("title-field").starts_with("modifier = Modifier.fillMaxWidth()"));
        assert!(modifier_of("wide-btn").starts_with("modifier = Modifier.fillMaxWidth()"));
        let capped = modifier_of("capped-field");
        assert!(!capped.starts_with("modifier = Modifier.fillMaxWidth()"), "{capped}");
        assert!(capped.contains(".widthIn(max = 400.dp)"), "{capped}");
        for part in ["row-field", "shared-field", "plain-field", "half-btn"] {
            assert!(!modifier_of(part).contains("fillMaxWidth"), "{part}:\n{out}");
        }
        // In a Row the percentage is a share of it: the field takes the
        // slack, the button half. A part also used outside a Row gets no
        // weight (it does not resolve there), and a capped field keeps its
        // own `widthIn`, which already decides the width.
        assert!(modifier_of("row-field").starts_with("modifier = Modifier.weight(1f)"), "{out}");
        assert!(modifier_of("half-btn").starts_with("modifier = Modifier.weight(0.5f)"), "{out}");
        for part in ["shared-field", "row-capped-field", "title-field", "plain-field"] {
            assert!(!modifier_of(part).contains(".weight("), "{part}:\n{out}");
        }
    }

    /// A `Text`'s own part style reaches the `Text` call, with no `font-size`
    /// prop needed. Before, a plain label ignored its part and fell back to
    /// Material's black, invisible on a dark theme (the toolkit EmptyState
    /// heading, DraftEditor's field labels). An unstyled `Text` keeps the
    /// labelled `Text(text = …)` shape, and an inherited colour still loses
    /// to the part's own.
    #[test]
    fn text_wears_its_own_part_style() {
        let m = component("Labels", vec![], vec![]);
        let content = |value: &str| LayoutProp {
            name: "content".into(),
            value: LayoutPropValue::String(value.into()),
        };
        let text = |part: &str, value: &str| styled_node("Text", part, vec![content(value)], vec![]);
        let l = layout(
            "Labels",
            node(
                "Column",
                vec![],
                vec![
                    text("title", "Heading"),
                    node("Text", vec![content("Plain")], vec![]),
                    styled_node(
                        "Column",
                        "panel",
                        vec![],
                        vec![text("note", "Muted"), text("bare", "Inherited")],
                    ),
                ],
            ),
        );
        let style = style_def(
            "Labels",
            vec![
                part(
                    "title",
                    vec![
                        sprop("color", "#f9fafb"),
                        sprop("font-size", "18"),
                        sprop("font-weight", "600"),
                    ],
                    vec![],
                ),
                part("panel", vec![sprop("color", "#111111")], vec![]),
                part("note", vec![sprop("color", "#9ca3af")], vec![]),
            ],
        );
        let out = from_pipeline(&m, &l, &style).unwrap().output;
        let line = |needle: &str| {
            out.lines()
                .find(|line| line.contains(needle))
                .unwrap_or_else(|| panic!("no line with {needle}:\n{out}"))
                .to_string()
        };
        let title = line("\"Heading\"");
        assert!(title.contains("color = Color(0xFFF9FAFB)"), "{title}");
        assert!(title.contains("fontSize = 18.sp"), "{title}");
        assert!(title.contains("fontWeight = FontWeight."), "{title}");
        assert!(out.contains("Text(text = \"Plain\")"), "{out}");
        let muted = line("\"Muted\"");
        assert!(muted.contains("color = Color(0xFF9CA3AF)"), "{muted}");
        assert!(!muted.contains("0xFF111111"), "{muted}");
        let inherited = line("\"Inherited\"");
        assert!(inherited.contains("color = Color(0xFF111111)"), "{inherited}");
    }

    /// Calendar's shape: seven `14.2857%` day names in a Row become equal
    /// weights, and `14.2857%` cells in a wrapping Row (a FlowRow, not
    /// RowScope) take a FLOORED fraction of it, so seven fit a line. A
    /// malformed or out-of-range percentage keeps the plain default, and a
    /// file with no fraction carries no helper.
    #[test]
    fn percentage_widths_share_rows_and_fill_fractions() {
        let m = component("Month", vec![], vec![]);
        let day = |part: &str, name: &str| {
            styled_node(
                "Text",
                part,
                vec![LayoutProp {
                    name: "content".into(),
                    value: LayoutPropValue::String(name.into()),
                }],
                vec![],
            )
        };
        let l = layout(
            "Month",
            node(
                "Column",
                vec![],
                vec![
                    styled_node(
                        "Row",
                        "names",
                        vec![],
                        vec![day("name-a", "Sun"), day("name-b", "Mon")],
                    ),
                    styled_node(
                        "Row",
                        "grid",
                        vec![],
                        vec![styled_node("Column", "cell", vec![], vec![])],
                    ),
                    styled_node("Column", "half", vec![], vec![]),
                    styled_node("Column", "too-wide", vec![], vec![]),
                    styled_node("Column", "not-a-number", vec![], vec![]),
                ],
            ),
        );
        let seventh = || sprop("width", "\"14.2857%\"");
        let style = style_def(
            "Month",
            vec![
                part("name-a", vec![seventh()], vec![]),
                part("name-b", vec![seventh()], vec![]),
                part("grid", vec![sprop("flex-wrap", "wrap")], vec![]),
                part("cell", vec![seventh(), sprop("padding", "6")], vec![]),
                part("half", vec![sprop("width", "50%"), sprop("padding", "1")], vec![]),
                part("too-wide", vec![sprop("width", "150%"), sprop("padding", "1")], vec![]),
                part("not-a-number", vec![sprop("width", "x%"), sprop("padding", "1")], vec![]),
            ],
        );
        let out = from_pipeline(&m, &l, &style).unwrap().output;
        assert!(out.contains("Text(text = \"Sun\", modifier = Modifier.weight(0.142857f))"), "{out}");
        assert!(out.contains("Text(text = \"Mon\", modifier = Modifier.weight(0.142857f))"), "{out}");
        // A wrapping Row of fraction-width cells is `_MosaicWrapRow`, whose
        // items take their width from the row (`wrap_rows_and_items`).
        assert!(out.contains("_MosaicWrapRow("), "{out}");
        assert!(!out.contains("FlowRow("), "{out}");
        assert!(out.contains("modifier = Modifier._mosaicWrapItem(0.142857f)"), "{out}");
        assert!(out.contains("private fun _MosaicWrapRow("), "{out}");
        // Outside a Row, a percentage fills a floored fraction of the parent.
        assert!(out.contains("modifier = Modifier._mosaicFillFraction(0.5f)"), "{out}");
        assert!(out.contains("private fun Modifier._mosaicFillFraction(fraction: Float)"), "{out}");
        assert!(out.contains("kotlin.math.floor(constraints.maxWidth * fraction)"), "{out}");
        assert!(out.contains("import androidx.compose.ui.layout.layout"), "{out}");
        // Out of range and malformed: the plain default, nothing interpolated.
        assert_eq!(out.matches("_mosaicFillFraction(").count(), 2, "{out}");
        assert!(!out.contains("1.5f") && !out.contains("x%"), "{out}");

        let plain = style_def("Month", vec![part("cell", vec![sprop("padding", "6")], vec![])]);
        let out = from_pipeline(&m, &l, &plain).unwrap().output;
        assert!(!out.contains("_mosaicFillFraction"), "{out}");
        assert!(!out.contains("_MosaicWrapRow"), "{out}");
        assert!(!out.contains("import androidx.compose.ui.layout.layout"), "{out}");
    }

    #[test]
    fn percent_width_fraction_reads_only_finite_percentages_in_range() {
        let w = |value: &str| percent_width_fraction(&[sprop("width", value)]);
        assert_eq!(w("100%"), Some(1.0));
        assert_eq!(w("\"14.2857%\"").map(kotlin_fraction).as_deref(), Some("0.142857"));
        assert_eq!(w(" 50 % ").map(kotlin_fraction).as_deref(), Some("0.5"));
        assert_eq!(w("0.0001%").map(kotlin_fraction).as_deref(), Some("0.000001"));
        for bad in [
            "0%", "-5%", "150%", "NaN%", "inf%", "12px", "50", "%", "1e400%", "0.00004%", "1e-320%",
        ] {
            assert_eq!(w(bad), None, "{bad}");
        }
    }

    fn visicalc_grid_triple() -> (MosmodelComponent, LayoutDef, StyleDef) {
        let m = component(
            "Grid",
            vec![
                slot(
                    "column-headers",
                    SlotType::List(Box::new(ListInnerType::Text)),
                    true,
                ),
                slot(
                    "viewport-rows",
                    SlotType::List(Box::new(ListInnerType::List(Box::new(ListInnerType::Text)))),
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
                slot("edit-content", SlotType::Text, true),
            ],
            vec![
                emit_decl(
                    "onFormulaChange",
                    vec![param("value", EmitPayloadType::Text)],
                ),
                emit_decl("onEditCommit", vec![]),
                emit_decl("onEditCancel", vec![]),
            ],
        );

        // HostTableColGroup → For (each: column-widths, index: cw) { Col }
        let colgroup = node(
            "HostTableColGroup",
            vec![],
            vec![node(
                "For",
                vec![
                    slot_prop("each", "column-widths"),
                    LayoutProp {
                        name: "as".into(),
                        value: LayoutPropValue::Keyword("w".into()),
                    },
                    LayoutProp {
                        name: "index".into(),
                        value: LayoutPropValue::Keyword("cw".into()),
                    },
                ],
                vec![LayoutNode {
                    tag: "Col".into(),
                    part_name: Some("col".into()),
                    props: vec![],
                    children: vec![],
                }],
            )],
        );

        // HostTableHead → Row[header-row] → For(headers, index: ch) → Box[header-cell] → Text
        let head = node(
            "HostTableHead",
            vec![],
            vec![styled_node(
                "Row",
                "header-row",
                vec![],
                vec![node(
                    "For",
                    vec![
                        slot_prop("each", "column-headers"),
                        LayoutProp {
                            name: "as".into(),
                            value: LayoutPropValue::Keyword("h".into()),
                        },
                        LayoutProp {
                            name: "index".into(),
                            value: LayoutPropValue::Keyword("ch".into()),
                        },
                    ],
                    vec![styled_node(
                        "Box",
                        "header-cell",
                        vec![],
                        vec![node("Text", vec![expr_prop("content", "( h )")], vec![])],
                    )],
                )],
            )],
        );

        // HostTableBody → For(rows, index: r) → Row[data-row] → For(cells, index: c)
        //   → Box[cell] (state-when-selected/editing) → If(editing) HostInput Else Text
        let cell = styled_node(
            "Box",
            "cell",
            vec![
                expr_prop(
                    "state-when-selected",
                    "( r == selectedRow && c == selectedCol )",
                ),
                expr_prop("state-when-editing", "( r == editRow && c == editCol )"),
            ],
            vec![
                node(
                    "If",
                    vec![expr_prop("when", "( r == editRow && c == editCol )")],
                    vec![node(
                        "HostInput",
                        vec![
                            slot_prop("value", "edit-content"),
                            LayoutProp {
                                name: "onChange".into(),
                                value: LayoutPropValue::EmitRef("onFormulaChange".into()),
                            },
                        ],
                        vec![],
                    )],
                ),
                node(
                    "Else",
                    vec![],
                    vec![node("Text", vec![expr_prop("content", "( v )")], vec![])],
                ),
            ],
        );
        let body = node(
            "HostTableBody",
            vec![],
            vec![node(
                "For",
                vec![
                    slot_prop("each", "viewport-rows"),
                    LayoutProp {
                        name: "as".into(),
                        value: LayoutPropValue::Keyword("row".into()),
                    },
                    LayoutProp {
                        name: "index".into(),
                        value: LayoutPropValue::Keyword("r".into()),
                    },
                ],
                vec![styled_node(
                    "Row",
                    "data-row",
                    vec![],
                    vec![node(
                        "For",
                        vec![
                            LayoutProp {
                                name: "each".into(),
                                value: LayoutPropValue::Keyword("row".into()),
                            },
                            LayoutProp {
                                name: "as".into(),
                                value: LayoutPropValue::Keyword("v".into()),
                            },
                            LayoutProp {
                                name: "index".into(),
                                value: LayoutPropValue::Keyword("c".into()),
                            },
                        ],
                        vec![cell],
                    )],
                )],
            )],
        );

        let table = styled_node("HostTable", "sheet", vec![], vec![colgroup, head, body]);
        let l = layout("Grid", table);

        let s = style_def(
            "Grid",
            vec![
                part(
                    "sheet",
                    vec![
                        sprop("font-family", "monospace"),
                        sprop("font-size", "12px"),
                        sprop("color", "#cccccc"),
                        sprop("background", "#1e1e1e"),
                    ],
                    vec![],
                ),
                part(
                    "cell",
                    vec![
                        sprop("border-width", "1px"),
                        sprop("border-style", "solid"),
                        sprop("border-color", "#3f3f46"),
                        sprop("padding", "2px"),
                        sprop("height", "22px"),
                        sprop("text-align", "right"),
                    ],
                    vec![
                        state(
                            "selected",
                            vec![sprop("background", "#264f78"), sprop("color", "#ffffff")],
                        ),
                        state("editing", vec![sprop("background", "#1f4f3f")]),
                    ],
                ),
                part(
                    "header-cell",
                    vec![
                        sprop("background", "#2d2d30"),
                        sprop("color", "#9d9d9d"),
                        sprop("text-align", "center"),
                        sprop("border-width", "1px"),
                        sprop("border-color", "#3f3f46"),
                    ],
                    vec![],
                ),
            ],
        );

        (m, l, s)
    }

    fn component(name: &str, slots: Vec<SlotDecl>, emits: Vec<EmitDecl>) -> MosmodelComponent {
        MosmodelComponent {
            component: name.to_string(),
            slots,
            emits,
        }
    }

    fn slot(name: &str, ty: SlotType, required: bool) -> SlotDecl {
        SlotDecl {
            name: name.to_string(),
            r#type: ty,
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

    fn param(name: &str, ty: EmitPayloadType) -> EmitParam {
        EmitParam {
            name: name.to_string(),
            r#type: ty,
        }
    }

    fn layout(name: &str, root: LayoutNode) -> LayoutDef {
        LayoutDef {
            component_name: name.to_string(),
            root,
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

    /// `border-width: 0` means NO border, and must not emit one.
    ///
    /// Compose disagrees about what `0.dp` means here: `Dp.Hairline` IS
    /// `0.dp`, so `Modifier.border(0.dp, ..)` asks for a hairline -- a
    /// one-pixel stroke -- rather than for nothing. And it asks in
    /// `Color.Gray`, because a part declaring no width declares no colour
    /// either, so the emitter's unauthored default is what gets painted.
    /// Trestle emitted 59 of these.
    ///
    /// The non-zero case is this test's control: asserting an absence alone
    /// would also pass if the emitter had stopped emitting borders entirely.
    #[test]
    fn a_zero_width_border_emits_no_border_modifier() {
        let m = component("X", vec![], vec![]);
        let l = layout("X", styled_node("Box", "card", vec![], vec![]));

        let zero = from_pipeline(
            &m,
            &l,
            &style_def("X", vec![part("card", vec![sprop("border-width", "0")], vec![])]),
        )
        .unwrap()
        .output;
        assert!(
            !zero.contains(".border("),
            "an authored zero width must emit no border at all:\n{zero}"
        );

        // Control: the same part with a real width still gets its border,
        // so the assertion above is about the zero and not about borders.
        let one = from_pipeline(
            &m,
            &l,
            &style_def("X", vec![part("card", vec![sprop("border-width", "1")], vec![])]),
        )
        .unwrap()
        .output;
        assert!(
            one.contains(".border(1.dp,"),
            "a non-zero width must still emit its border:\n{one}"
        );
    }

    #[test]
    fn empty_component_emits_imports_and_function_shell() {
        let m = component("Empty", vec![], vec![]);
        let l = layout("Empty", node("Box", vec![], vec![]));
        let out = from_pipeline(&m, &l, &empty_style("Empty")).unwrap().output;
        assert!(out.contains("import androidx.compose.runtime.Composable"));
        assert!(out.contains("sealed class EmptyEvent {"));
        assert!(out.contains("abstract val mosaicName: String"));
        assert!(out.contains("open val mosaicPayload: Map<String, Any?> = emptyMap()"));
        assert!(out.contains("val mosaicEnvelope: Map<String, Any?>"));
        assert!(out.contains("@Composable\nfun Empty("));
        assert!(out.contains("dispatch: (EmptyEvent) -> Unit"));
    }

    /// `Stack` (UI29's layering container) lowers to Compose's `Box` — the
    /// same composable the plain `Box` primitive already uses, since
    /// `Box` natively stacks its children. Before this, any component
    /// using `Stack` hit `UnknownPrimitive` on this backend (found while
    /// wiring `task-app`'s icon assets — see `task-app-icon-assets-v1.md`).
    #[test]
    fn stack_lowers_to_compose_box() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node("Stack", vec![], vec![node("Text", vec![], vec![])]),
        );
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(out.contains("Box("), "expected a Box(...), got:\n{out}");
    }

    #[test]
    fn drag_family_emits_native_pointer_keyboard_and_semantic_runtime() {
        let m = component(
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
                    "onDragEnd",
                    vec![
                        param("key", EmitPayloadType::Text),
                        param("kind", EmitPayloadType::Text),
                        param("dropped", EmitPayloadType::Bool),
                    ],
                ),
                emit_decl(
                    "onDrop",
                    vec![
                        param("key", EmitPayloadType::Text),
                        param("kind", EmitPayloadType::Text),
                        param("target-key", EmitPayloadType::Text),
                        param("position", EmitPayloadType::Text),
                    ],
                ),
            ],
        );
        let draggable = node(
            "HostDraggable",
            vec![
                slot_prop("drag-key", "drag-key"),
                LayoutProp {
                    name: "drag-kind".into(),
                    value: LayoutPropValue::String("task".into()),
                },
                slot_prop("drag-disabled", "drag-disabled"),
                LayoutProp {
                    name: "onDragEnd".into(),
                    value: LayoutPropValue::EmitRef("onDragEnd".into()),
                },
            ],
            vec![node("Text", vec![], vec![])],
        );
        let target = node(
            "HostDropTarget",
            vec![
                LayoutProp {
                    name: "drop-key".into(),
                    value: LayoutPropValue::String("lane-a".into()),
                },
                slot_prop("accepts", "accepted-kinds"),
                LayoutProp {
                    name: "onDrop".into(),
                    value: LayoutPropValue::EmitRef("onDrop".into()),
                },
            ],
            vec![draggable],
        );
        let out = from_pipeline(
            &m,
            &layout("Board", node("Column", vec![], vec![target])),
            &empty_style("Board"),
        )
        .expect("emit Compose drag family")
        .output;

        for expected in [
            "dragAndDropSource",
            "dragAndDropTarget",
            "class _MosaicDragScope",
            "data.scopeId == scope.id",
            "Key.Spacebar, Key.Enter",
            "Key.Escape",
            "Key.DirectionRight",
            "liveRegion = LiveRegionMode.Polite",
            "CompositionLocalProvider(_mosaicDragScopeLocal provides `mosaic$dragScope`)",
            "key = dragKey.toString()",
            "disabled = _mosaicTruthy(dragDisabled)",
            "acceptsKinds = acceptedKinds",
            "dispatch(BoardEvent.DragEnd(dragKey.toString(), \"task\", dropped))",
            "dispatch(BoardEvent.Drop(data.key, data.kind, \"lane-a\", position))",
        ] {
            assert!(out.contains(expected), "missing `{expected}`:\n{out}");
        }
        // The component is shared with Android (UI89 §3.4): nothing desktop-only
        // may appear in it, not even an unused import -- Android's compiler
        // refuses `DragAndDropTransferAction` outright.
        for desktop_only in ["java.awt", "awtTransferable", "DragAndDropTransferAction", "androidx.compose.ui.window.Window"] {
            assert!(!out.contains(desktop_only), "`{desktop_only}` in a shared component:\n{out}");
        }
    }

    #[test]
    fn non_drag_component_omits_drag_runtime_and_experimental_opt_in() {
        let out = from_pipeline(
            &component("Plain", vec![], vec![]),
            &layout("Plain", node("Column", vec![], vec![])),
            &empty_style("Plain"),
        )
        .expect("emit plain component")
        .output;
        assert!(!out.contains("_MosaicDragScope"));
        assert!(!out.contains("ExperimentalComposeUiApi"));
    }

    #[test]
    fn parameterless_emit_becomes_data_object() {
        let m = component("X", vec![], vec![emit_decl("onCommit", vec![])]);
        let l = layout("X", node("Box", vec![], vec![]));
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            out.contains("data object Commit : XEvent()"),
            "expected data object Commit, got:\n{out}"
        );
        assert!(
            out.contains("override val mosaicName: String = \"onCommit\""),
            "expected Mosaic event name, got:\n{out}"
        );
    }

    #[test]
    fn one_param_emit_becomes_data_class() {
        let m = component(
            "X",
            vec![],
            vec![emit_decl(
                "onFormulaChange",
                vec![param("value", EmitPayloadType::Text)],
            )],
        );
        let l = layout("X", node("Box", vec![], vec![]));
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            out.contains("data class FormulaChange(val value: String) : XEvent()"),
            "expected data class FormulaChange, got:\n{out}"
        );
        assert!(
            out.contains("override val mosaicName: String = \"onFormulaChange\""),
            "expected Mosaic event name, got:\n{out}"
        );
        assert!(
            out.contains(
                "override val mosaicPayload: Map<String, Any?> get() = mapOf(\"value\" to value)"
            ),
            "expected Mosaic payload map, got:\n{out}"
        );
    }

    #[test]
    fn slot_appears_as_typed_parameter() {
        let m = component("X", vec![slot("formula", SlotType::Text, true)], vec![]);
        let l = layout("X", node("Box", vec![], vec![]));
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            out.contains("formula: String,"),
            "expected typed parameter, got:\n{out}"
        );
    }

    #[test]
    fn optional_slot_emits_nullable_type() {
        let m = component("X", vec![slot("formula", SlotType::Text, false)], vec![]);
        let l = layout("X", node("Box", vec![], vec![]));
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            out.contains("formula: String?,"),
            "expected nullable parameter, got:\n{out}"
        );
    }

    #[test]
    fn defaulted_slots_emit_non_nullable_parameters_with_native_defaults() {
        let mut title = slot("title", SlotType::Text, false);
        title.default = Some(SlotDefault::Text("Ready".into()));
        let mut count = slot("count", SlotType::Number, false);
        count.default = Some(SlotDefault::Number(3.0));
        let mut enabled = slot("enabled", SlotType::Bool, false);
        enabled.default = Some(SlotDefault::Bool(true));
        let m = component("X", vec![title, count, enabled], vec![]);
        let l = layout("X", node("Box", vec![], vec![]));
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;

        assert!(out.contains("title: String = \"Ready\","), "{out}");
        assert!(out.contains("count: Double = 3.0,"), "{out}");
        assert!(out.contains("enabled: Boolean = true,"), "{out}");
    }

    #[test]
    fn root_container_children_split_into_private_composables() {
        let m = component("X", vec![slot("title", SlotType::Text, true)], vec![]);
        let l = layout(
            "X",
            node(
                "Column",
                vec![],
                vec![
                    node(
                        "Text",
                        vec![LayoutProp {
                            name: "content".into(),
                            value: LayoutPropValue::SlotRef("title".into()),
                        }],
                        vec![],
                    ),
                    node(
                        "Text",
                        vec![LayoutProp {
                            name: "content".into(),
                            value: LayoutPropValue::String("second".into()),
                        }],
                        vec![],
                    ),
                ],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(out.contains("fun X("));
        assert!(out.contains("XSection0("));
        assert!(out.contains("private fun XSection0("));
        assert!(out.contains("private fun XSection1("));
    }

    /// Compose Rows must measure ordinary siblings intrinsically. CSS flexbox
    /// shrinks a `width: 100%` child around later siblings, but Compose's
    /// `fillMaxWidth()` consumes the Row before those siblings are measured.
    /// The TaskApp shell also splits its root Row into section functions, so
    /// those functions must retain an explicit RowScope receiver.
    #[test]
    fn row_children_use_weight_and_intrinsic_measurement_in_split_sections() {
        let topbar = styled_node(
            "Row",
            "topbar",
            vec![],
            vec![
                styled_node(
                    "Column",
                    "title",
                    vec![],
                    vec![node("Text", vec![], vec![])],
                ),
                styled_node(
                    "Row",
                    "progress",
                    vec![],
                    vec![node("Text", vec![], vec![])],
                ),
            ],
        );
        let root = node(
            "Row",
            vec![],
            vec![
                styled_node("Column", "rail", vec![], vec![]),
                styled_node("Column", "main", vec![], vec![topbar]),
            ],
        );
        let styles = style_def(
            "X",
            vec![
                part("rail", vec![sprop("width", "236px")], vec![]),
                part("main", vec![sprop("flex-grow", "1")], vec![]),
                part("topbar", vec![sprop("gap", "18px")], vec![]),
                part("title", vec![sprop("width", "100%")], vec![]),
                part("progress", vec![sprop("gap", "10px")], vec![]),
            ],
        );
        let out = from_pipeline(&component("X", vec![], vec![]), &layout("X", root), &styles)
            .unwrap()
            .output;

        assert!(out.contains("import androidx.compose.foundation.layout.RowScope"));
        assert!(out.contains("private fun RowScope.XSection1("), "{out}");
        assert!(
            out.matches(".weight(1f)").count() >= 2,
            "main flex-grow and title width must both become weights:\n{out}"
        );
        // The `progress` part authors `gap: 10px`, so since #14804 it takes
        // the multi-line form to carry its arrangement. The claim this test
        // makes is about WIDTH, not about formatting, so assert the width:
        // the group keeps a bare `Modifier` rather than gaining a fill.
        let progress = out
            .split("Arrangement.spacedBy(10.dp)")
            .next()
            .expect("progress group must emit its authored gap");
        let opener = progress
            .rfind("Row(")
            .map(|i| &progress[i..])
            .expect("gap must belong to a Row");
        // UI59 §4 -- this test's claim is INTRINSIC WIDTH, and that still
        // holds; only its spelling moved. A Row child now carries
        // `wrapContentWidth(unbounded = true)`, which is what intrinsic
        // width means once the universal floor exists -- previously the
        // bare `Modifier,` meant "whatever the Row leaves you", which is
        // how this group could be starved to zero. The assertion is
        // rewritten to the property so it cannot pass on a fill.
        assert!(
            !opener.contains("fillMaxWidth"),
            "the progress group must not gain a fill:\n{out}"
        );
        assert!(
            opener.contains("wrapContentWidth(unbounded = true)"),
            "the progress group must keep intrinsic width:\n{out}"
        );

    }

    #[test]
    fn row_weight_rejects_invalid_or_non_positive_flex_grow() {
        assert_eq!(
            compose_row_weight(&[sprop("flex-grow", "2.5")]),
            Some("2.5".to_string())
        );
        assert_eq!(
            compose_row_weight(&[sprop("width", "100%")]),
            Some("1".to_string())
        );
        for value in ["0", "-1", "NaN", "infinity", "wide"] {
            assert_eq!(compose_row_weight(&[sprop("flex-grow", value)]), None);
        }
    }

    #[test]
    fn row_with_text_and_input_emits_expected_kotlin() {
        let m = component(
            "FormulaBar",
            vec![
                slot("cell-address", SlotType::Text, true),
                slot("formula", SlotType::Text, true),
                slot("read-only", SlotType::Bool, true),
            ],
            vec![
                emit_decl(
                    "onFormulaChange",
                    vec![param("value", EmitPayloadType::Text)],
                ),
                emit_decl("onCommit", vec![]),
                emit_decl("onCancel", vec![]),
            ],
        );
        let l = layout(
            "FormulaBar",
            node(
                "Row",
                vec![],
                vec![
                    node(
                        "Text",
                        vec![LayoutProp {
                            name: "content".into(),
                            value: LayoutPropValue::SlotRef("cell-address".into()),
                        }],
                        vec![],
                    ),
                    node(
                        "HostInput",
                        vec![
                            LayoutProp {
                                name: "value".into(),
                                value: LayoutPropValue::SlotRef("formula".into()),
                            },
                            LayoutProp {
                                name: "read-only".into(),
                                value: LayoutPropValue::SlotRef("read-only".into()),
                            },
                            LayoutProp {
                                name: "onChange".into(),
                                value: LayoutPropValue::EmitRef("onFormulaChange".into()),
                            },
                        ],
                        vec![],
                    ),
                ],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("FormulaBar"))
            .unwrap()
            .output;

        assert!(out.contains("Row(modifier = Modifier.fillMaxWidth()) {"));
        assert!(out.contains("Text(text = cellAddress)"));
        assert!(out.contains("BasicTextField("));
        assert!(out.contains("value = formula,"));
        assert!(
            out.contains("FormulaBarEvent.FormulaChange(v)"),
            "expected real dispatch call, got:\n{out}"
        );
        assert!(out.contains("enabled = !(_mosaicTruthy(readOnly)),"));
    }

    #[test]
    fn host_input_preserves_literal_value_placeholder_and_read_only() {
        let m = component("Search", vec![], vec![]);
        let l = layout(
            "Search",
            node(
                "HostInput",
                vec![
                    LayoutProp {
                        name: "value".into(),
                        value: LayoutPropValue::String("query".into()),
                    },
                    LayoutProp {
                        name: "placeholder".into(),
                        value: LayoutPropValue::String("Search cards".into()),
                    },
                    LayoutProp {
                        name: "read-only".into(),
                        value: LayoutPropValue::Keyword("true".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Search"))
            .expect("emit literal input contract")
            .output;

        assert!(out.contains("value = \"query\","), "got:\n{out}");
        assert!(out.contains("if (\"query\".isEmpty()) {"), "got:\n{out}");
        assert!(out.contains("Text(text = \"Search cards\")"), "got:\n{out}");
        assert!(out.contains("innerTextField()"), "got:\n{out}");
        assert!(out.contains("enabled = !(true),"), "got:\n{out}");
    }

    #[test]
    fn host_input_accessible_name_lowers_literal_and_slot_values() {
        let m = component(
            "Search",
            vec![slot("spoken-title", SlotType::Text, true)],
            vec![],
        );
        for (value, expected) in [
            (
                LayoutPropValue::String("Task name".into()),
                "contentDescription = \"Task name\"",
            ),
            (
                LayoutPropValue::SlotRef("spoken-title".into()),
                "contentDescription = spokenTitle",
            ),
        ] {
            let l = layout(
                "Search",
                node(
                    "HostInput",
                    vec![LayoutProp {
                        name: "a11y-label".into(),
                        value,
                    }],
                    vec![],
                ),
            );
            let out = from_pipeline(&m, &l, &empty_style("Search"))
                .unwrap()
                .output;
            assert!(out.contains(expected), "expected {expected} in:\n{out}");
        }
    }

    #[test]
    fn text_accessibility_metadata_lowers_to_compose_semantics() {
        let m = component(
            "Title",
            vec![slot("spoken-title", SlotType::Text, true)],
            vec![],
        );
        let l = layout(
            "Title",
            node(
                "Text",
                vec![
                    LayoutProp {
                        name: "content".into(),
                        value: LayoutPropValue::String("Visible title".into()),
                    },
                    slot_prop("a11y-label", "spoken-title"),
                    LayoutProp {
                        name: "a11y-role".into(),
                        value: LayoutPropValue::Keyword("heading".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Title")).unwrap().output;
        assert!(out.contains("import androidx.compose.ui.semantics.clearAndSetSemantics"));
        assert!(out.contains("import androidx.compose.ui.semantics.heading"));
        assert!(out.contains(
            "Text(text = \"Visible title\", modifier = Modifier.clearAndSetSemantics { contentDescription = spokenTitle; heading() })"
        ));

        let hidden = layout(
            "Hidden",
            node(
                "Text",
                vec![LayoutProp {
                    name: "a11y-role".into(),
                    value: LayoutPropValue::Keyword("none".into()),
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
        assert!(
            hidden_out.contains("Text(text = \"\", modifier = Modifier.clearAndSetSemantics { })")
        );
    }

    #[test]
    fn host_input_commit_supplies_current_value_to_single_payload_event() {
        let m = component(
            "Cell",
            vec![slot("edit-value", SlotType::Text, true)],
            vec![emit_decl(
                "onCommit",
                vec![param("value", EmitPayloadType::Text)],
            )],
        );
        let l = layout(
            "Cell",
            node(
                "HostInput",
                vec![
                    slot_prop("value", "edit-value"),
                    LayoutProp {
                        name: "onCommit".into(),
                        value: LayoutPropValue::EmitRef("onCommit".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Cell"))
            .expect("emit input commit payload")
            .output;

        assert!(out.contains(
            "keyboardActions = KeyboardActions(onDone = { dispatch(CellEvent.Commit(editValue)) }),"
        ));
    }

    /// #15930 — `ImeAction.Done` would take the soft keyboard's newline key
    /// away from a text area, so a multiline field with `onCommit` keeps
    /// the default action and gets no `onDone`; a single-line one still
    /// commits from the IME, as before.
    #[test]
    fn multiline_host_input_keeps_the_newline_key() {
        let m = component(
            "Editor",
            vec![slot("v", SlotType::Text, true)],
            vec![emit_decl("onSave", vec![])],
        );
        let make = |multiline: &str| {
            let l = layout(
                "Editor",
                styled_node(
                    "HostInput",
                    "editor-input",
                    vec![
                        slot_prop("value", "v"),
                        LayoutProp {
                            name: "multiline".into(),
                            value: LayoutPropValue::Keyword(multiline.into()),
                        },
                        LayoutProp {
                            name: "onCommit".into(),
                            value: LayoutPropValue::EmitRef("onSave".into()),
                        },
                    ],
                    vec![],
                ),
            );
            from_pipeline(&m, &l, &empty_style("Editor")).expect("emit").output
        };
        let multi = make("true");
        assert!(multi.contains("singleLine = false,"), "{multi}");
        assert!(!multi.contains("ImeAction.Done"), "{multi}");
        assert!(!multi.contains("onDone"), "{multi}");
        let single = make("false");
        assert!(single.contains("singleLine = true,"), "{single}");
        assert!(single.contains("keyboardActions = KeyboardActions(onDone = { dispatch(EditorEvent.Save) }),"), "{single}");
        assert!(!single.contains("onPreviewKeyEvent"), "{single}");
    }

    /// UI25 §4 — a text area commits on Ctrl+Enter, or Cmd+Enter on macOS,
    /// from a hardware keyboard. The preview handler sees the key before
    /// BasicTextField does, so consuming it keeps the chord out of the text;
    /// bare Enter is left alone and inserts its newline. A text-payload
    /// commit carries the field's value, as the single-line `onDone` does.
    #[test]
    fn multiline_host_input_commits_on_ctrl_or_cmd_enter() {
        let m = component(
            "Editor",
            vec![slot("v", SlotType::Text, true)],
            vec![emit_decl("onSave", vec![param("value", EmitPayloadType::Text)])],
        );
        for tag in ["HostInput", "Input"] {
            let l = layout(
                "Editor",
                styled_node(
                    tag,
                    "editor-input",
                    vec![
                        slot_prop("value", "v"),
                        LayoutProp {
                            name: "multiline".into(),
                            value: LayoutPropValue::Keyword("true".into()),
                        },
                        LayoutProp {
                            name: "onCommit".into(),
                            value: LayoutPropValue::EmitRef("onSave".into()),
                        },
                    ],
                    vec![],
                ),
            );
            let out = from_pipeline(&m, &l, &empty_style("Editor")).expect("emit").output;
            assert!(
                out.contains(
                    ".onPreviewKeyEvent { event -> if (event.type == KeyEventType.KeyDown && (event.key == Key.Enter || event.key == Key.NumPadEnter) && (event.isCtrlPressed || event.isMetaPressed)) { dispatch(EditorEvent.Save(v)); true } else false }"
                ),
                "{tag}: {out}"
            );
            for import in [
                "import androidx.compose.ui.input.key.Key\n",
                "import androidx.compose.ui.input.key.KeyEventType\n",
                "import androidx.compose.ui.input.key.isCtrlPressed\n",
                "import androidx.compose.ui.input.key.isMetaPressed\n",
                "import androidx.compose.ui.input.key.key\n",
                "import androidx.compose.ui.input.key.onPreviewKeyEvent\n",
                "import androidx.compose.ui.input.key.type\n",
            ] {
                assert_eq!(out.matches(import).count(), 1, "{tag}: `{import}` once in {out}");
            }
        }
    }

    #[test]
    fn legacy_multiline_input_emits_native_compose_editor() {
        let m = component(
            "Notes",
            vec![slot("body-value", SlotType::Text, true)],
            vec![emit_decl(
                "onBodyChange",
                vec![param("value", EmitPayloadType::Text)],
            )],
        );
        let l = layout(
            "Notes",
            styled_node(
                "Input",
                "notes-body-input",
                vec![
                    slot_prop("value", "body-value"),
                    LayoutProp {
                        name: "multiline".into(),
                        value: LayoutPropValue::Keyword("true".into()),
                    },
                    LayoutProp {
                        name: "onChange".into(),
                        value: LayoutPropValue::EmitRef("onBodyChange".into()),
                    },
                ],
                vec![],
            ),
        );
        let output = from_pipeline(&m, &l, &empty_style("Notes"))
            .expect("emit legacy multiline Input")
            .output;

        assert!(output.contains("BasicTextField("));
        assert!(output.contains("value = bodyValue,"));
        assert!(output.contains("singleLine = false,"));
        assert!(output.contains("minLines = 8,"));
        assert!(output.contains("NotesEvent.BodyChange(v)"));
    }

    #[test]
    fn host_input_part_style_reaches_modifier_and_text_style() {
        let m = component(
            "NoteTypeEditor",
            vec![slot("name-value", SlotType::Text, true)],
            vec![emit_decl(
                "onNameChange",
                vec![param("value", EmitPayloadType::Text)],
            )],
        );
        let l = layout(
            "NoteTypeEditor",
            styled_node(
                "HostInput",
                "note-type-name-input",
                vec![
                    slot_prop("value", "name-value"),
                    LayoutProp {
                        name: "onChange".into(),
                        value: LayoutPropValue::EmitRef("onNameChange".into()),
                    },
                ],
                vec![],
            ),
        );
        let s = style_def(
            "NoteTypeEditor",
            vec![part(
                "note-type-name-input",
                vec![
                    sprop("background", "#0f172a"),
                    sprop("border-width", "1"),
                    sprop("border-color", "#334155"),
                    sprop("color", "#f8fafc"),
                    sprop("padding", "8"),
                ],
                vec![],
            )],
        );
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        assert!(out.contains("import androidx.compose.ui.text.TextStyle"));
        assert!(
            out.contains(".background(Color(0xFF0F172A))"),
            "got:\n{out}"
        );
        assert!(
            out.contains(".border(1.dp, Color(0xFF334155))"),
            "got:\n{out}"
        );
        assert!(out.contains(".padding(8.dp)"), "got:\n{out}");
        assert!(
            out.contains("textStyle = TextStyle(color = Color(0xFFF8FAFC)),"),
            "got:\n{out}"
        );
    }

    // ── UI41, #12028 item 1: `elevation` → `Modifier.shadow` ───────────

    #[test]
    fn box_with_elevation_raised_emits_shadow_before_background() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            styled_node("Box", "task-card", vec![], vec![node("Text", vec![], vec![])]),
        );
        let s = style_def(
            "X",
            vec![part(
                "task-card",
                vec![
                    sprop(
                        "box-shadow",
                        "0 1px 2px rgba(60,45,25,.05), 0 4px 14px rgba(60,45,25,.05)",
                    ),
                    sprop("elevation", "raised"),
                    sprop("background", "#ffffff"),
                ],
                vec![],
            )],
        );
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        assert!(
            out.contains("import androidx.compose.ui.draw.shadow"),
            "got:\n{out}"
        );
        assert!(out.contains(".shadow(4.dp)"), "got:\n{out}");
        let shadow_idx = out.find(".shadow(4.dp)").unwrap();
        let background_idx = out.find(".background(Color(0xFFFFFFFF))").unwrap();
        assert!(
            shadow_idx < background_idx,
            ".shadow must precede .background so the shadow isn't painted \
             over — got:\n{out}"
        );
        // The raw box-shadow CSS value never leaks into the modifier
        // chain — `elevation` is the only signal Compose reads.
        assert!(!out.contains("rgba(60,45,25"), "got:\n{out}");
        assert!(
            dropped_style_properties(&s).is_empty(),
            "the native elevation output must consume its non-inset CSS companion"
        );
    }

    #[test]
    fn box_with_elevation_overlay_emits_deeper_shadow() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            styled_node("Box", "toast", vec![], vec![node("Text", vec![], vec![])]),
        );
        let s = style_def(
            "X",
            vec![part("toast", vec![sprop("elevation", "overlay")], vec![])],
        );
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        assert!(out.contains(".shadow(16.dp)"), "got:\n{out}");
    }

    #[test]
    fn box_shadow_without_elevation_emits_no_shadow_modifier() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            styled_node("Box", "card", vec![], vec![node("Text", vec![], vec![])]),
        );
        let s = style_def(
            "X",
            vec![part(
                "card",
                vec![sprop("box-shadow", "0 1px 2px rgba(0,0,0,.1)")],
                vec![],
            )],
        );
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        assert!(!out.contains(".shadow("), "got:\n{out}");
        assert!(
            !out.contains("import androidx.compose.ui.draw.shadow"),
            "got:\n{out}"
        );
        let drops = dropped_style_properties(&s);
        assert_eq!(drops.len(), 1, "got: {drops:?}");
        assert_eq!(drops[0].name, "box-shadow");
    }

    #[test]
    fn inset_box_shadow_alongside_elevation_still_emits_shadow_from_elevation_only() {
        // The theme-toggle moon-icon `inset` hack: `elevation` is the only
        // signal read, so an `inset` box-shadow value alongside a real
        // `elevation` declaration behaves identically to any other
        // box-shadow value — it's ignored, not specially detected.
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            styled_node("Box", "moon", vec![], vec![node("Text", vec![], vec![])]),
        );
        let s = style_def(
            "X",
            vec![part(
                "moon",
                vec![
                    sprop("box-shadow", "5px -5px 0 0 #000 inset"),
                    sprop("elevation", "raised"),
                ],
                vec![],
            )],
        );
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        assert!(out.contains(".shadow(4.dp)"), "got:\n{out}");
        let drops = dropped_style_properties(&s);
        assert_eq!(drops.len(), 1, "got: {drops:?}");
        assert_eq!(drops[0].name, "box-shadow");
    }

    #[test]
    fn part_with_no_elevation_omits_shadow_import_entirely() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            styled_node(
                "Box",
                "plain",
                vec![],
                vec![node("Text", vec![], vec![])],
            ),
        );
        let s = style_def(
            "X",
            vec![part("plain", vec![sprop("background", "#eeeeee")], vec![])],
        );
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        assert!(
            !out.contains("import androidx.compose.ui.draw.shadow"),
            "got:\n{out}"
        );
    }

    /// #12028 item 1's XAML PR found a real gap: `Row`/`Column` and
    /// `HostDraggable` never wired up elevation because XAML has
    /// per-primitive emitter functions. Compose's `Box`/`Row`/`Column` all
    /// share one `emit_container`, so a `Row` with `elevation` must pick
    /// up `.shadow` for free — this test locks in that architectural
    /// difference rather than assuming it.
    #[test]
    fn row_with_elevation_emits_shadow_same_as_box() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            styled_node(
                "Row",
                "toolbar",
                vec![],
                vec![node("Text", vec![], vec![])],
            ),
        );
        let s = style_def(
            "X",
            vec![part("toolbar", vec![sprop("elevation", "raised")], vec![])],
        );
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        assert!(out.contains(".shadow(4.dp)"), "got:\n{out}");
    }

    /// Same architectural claim as the `Row` test above, for
    /// `HostDraggable` — XAML's other real gap (a custom `ContentControl`
    /// subclass that couldn't use the shared shadow syntax at all).
    /// `emit_host_draggable` delegates straight to `emit_container("Column",
    /// ...)`, so no Compose-specific workaround is needed.
    #[test]
    fn host_draggable_with_elevation_emits_shadow() {
        let m = component("Board", vec![], vec![]);
        let l = layout(
            "Board",
            styled_node(
                "HostDraggable",
                "drag-card",
                vec![LayoutProp {
                    name: "drag-key".into(),
                    value: LayoutPropValue::String("card-1".into()),
                }],
                vec![node("Text", vec![], vec![])],
            ),
        );
        let s = style_def(
            "Board",
            vec![part(
                "drag-card",
                vec![sprop("elevation", "raised")],
                vec![],
            )],
        );
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        assert!(out.contains(".shadow(4.dp)"), "got:\n{out}");
    }

    #[test]
    fn host_button_with_parameterless_emit_dispatches_data_object() {
        let m = component("Bar", vec![], vec![emit_decl("onTap", vec![])]);
        let l = layout(
            "Bar",
            node(
                "HostButton",
                vec![
                    LayoutProp {
                        name: "label".into(),
                        value: LayoutPropValue::String("Go".into()),
                    },
                    LayoutProp {
                        name: "onTap".into(),
                        value: LayoutPropValue::EmitRef("onTap".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Bar")).unwrap().output;
        assert!(
            out.contains("dispatch(BarEvent.Tap)"),
            "expected dispatch(BarEvent.Tap), got:\n{out}"
        );
        assert!(out.contains("Text(text = \"Go\")"));
    }

    #[test]
    fn host_button_with_on_click_dispatches_data_object() {
        let m = component("Bar", vec![], vec![emit_decl("onClick", vec![])]);
        let l = layout(
            "Bar",
            node(
                "HostButton",
                vec![
                    LayoutProp {
                        name: "label".into(),
                        value: LayoutPropValue::String("Go".into()),
                    },
                    LayoutProp {
                        name: "onClick".into(),
                        value: LayoutPropValue::EmitRef("onClick".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Bar")).unwrap().output;
        assert!(
            out.contains("dispatch(BarEvent.Click)"),
            "expected dispatch(BarEvent.Click), got:\n{out}"
        );
        assert!(out.contains("Text(text = \"Go\")"));
    }

    #[test]
    fn host_button_projects_disabled_slot_and_part_to_native_control() {
        let m = component(
            "Bar",
            vec![slot("navigation-disabled", SlotType::Bool, true)],
            vec![emit_decl("onClick", vec![])],
        );
        let l = layout(
            "Bar",
            styled_node(
                "HostButton",
                "go-button",
                vec![
                    LayoutProp {
                        name: "label".into(),
                        value: LayoutPropValue::String("Go".into()),
                    },
                    slot_prop("disabled", "navigation-disabled"),
                    LayoutProp {
                        name: "onClick".into(),
                        value: LayoutPropValue::EmitRef("onClick".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Bar")).unwrap().output;
        assert!(
            out.contains("enabled = !_mosaicTruthy(navigationDisabled),"),
            "got:\n{out}"
        );
        assert!(
            out.contains("modifier = Modifier.testTag(\"go-button\"),"),
            "got:\n{out}"
        );
        assert!(out.contains("import androidx.compose.ui.platform.testTag"));
    }

    /// UI86: `selected:` joins the button's semantics block, alongside any
    /// accessible name, and imports the property only when used.
    #[test]
    fn host_button_selected_lowers_to_semantics_selected() {
        let m = component("Bar", vec![], vec![]);
        let selected = |value: LayoutPropValue| LayoutProp {
            name: "selected".to_string(),
            value,
        };
        for (value, expected) in [
            (LayoutPropValue::Keyword("false".into()), "this.selected = false"),
            (
                LayoutPropValue::SlotRef("is-current".into()),
                "this.selected = _mosaicTruthy(isCurrent)",
            ),
            (
                LayoutPropValue::Keyword("flag".into()),
                "this.selected = _mosaicTruthy(flag)",
            ),
            (
                LayoutPropValue::Expr("( i == selectedIndex )".into()),
                "this.selected = _mosaicTruthy(( i == selectedIndex ))",
            ),
        ] {
            let node = styled_node("HostButton", "toggle", vec![selected(value)], vec![]);
            assert!(host_button_selected_is_native(&node));
            let out = from_pipeline(&m, &layout("Bar", node), &empty_style("Bar"))
                .unwrap()
                .output;
            assert!(
                out.contains(&format!(".semantics {{ {expected} }}")),
                "expected {expected} in:\n{out}"
            );
            assert!(out.contains("import androidx.compose.ui.semantics.selected"));
        }

        // With a name, both land in one block, name first.
        let node = styled_node(
            "HostButton",
            "toggle",
            vec![
                expr_prop("a11y-label", "( row [ 16 ] )"),
                selected(LayoutPropValue::Keyword("true".into())),
            ],
            vec![],
        );
        let out = from_pipeline(&m, &layout("Bar", node), &empty_style("Bar"))
            .unwrap()
            .output;
        assert!(
            out.contains("?.let { contentDescription = it }; this.selected = true }"),
            "{out}"
        );

        // Absent: no import, no semantics.
        let node = styled_node("HostButton", "toggle", vec![], vec![]);
        assert!(!host_button_selected_is_native(&node));
        let out = from_pipeline(&m, &layout("Bar", node), &empty_style("Bar"))
            .unwrap()
            .output;
        assert!(!out.contains("semantics.selected"), "{out}");
        assert!(!out.contains(".semantics {"), "{out}");

        // A string is not a state.
        let node = styled_node(
            "HostButton",
            "toggle",
            vec![selected(LayoutPropValue::String("true".into()))],
            vec![],
        );
        assert!(!host_button_selected_is_native(&node));
    }

    #[test]
    fn host_button_projects_expression_accessible_label_to_semantics() {
        let m = component("Bar", vec![], vec![]);
        let l = layout(
            "Bar",
            styled_node(
                "HostButton",
                "toggle",
                vec![
                    expr_prop("label", "( row [ 0 ] )"),
                    expr_prop("a11y-label", "( row [ 16 ] )"),
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Bar")).unwrap().output;
        assert!(
            out.contains(
                "modifier = Modifier.testTag(\"toggle\").semantics { (( row [ 16 ] )).toString().takeIf { it.isNotEmpty() }?.let { contentDescription = it } },"
            ),
            "expected native accessible name on the button, got:\n{out}"
        );
    }

    /// #15427: an empty run-time name must not become an empty
    /// contentDescription, and a literal "" is not written at all.
    #[test]
    fn host_button_empty_literal_accessible_name_is_not_written() {
        let m = component("Bar", vec![], vec![]);
        let l = layout(
            "Bar",
            node(
                "HostButton",
                vec![
                    expr_prop("label", "( row [ 0 ] )"),
                    LayoutProp {
                        name: "a11y-label".into(),
                        value: LayoutPropValue::String(String::new()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Bar")).unwrap().output;
        assert!(!out.contains("contentDescription = \"\""), "got:\n{out}");
        assert!(!out.contains(".semantics {"), "got:\n{out}");
    }

    #[test]
    fn host_input_projects_part_to_native_control_test_tag() {
        let m = component("Bar", vec![slot("address", SlotType::Text, true)], vec![]);
        let l = layout(
            "Bar",
            styled_node(
                "HostInput",
                "address-input",
                vec![slot_prop("value", "address")],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Bar")).unwrap().output;
        assert!(
            out.contains("modifier = Modifier.testTag(\"address-input\"),"),
            "got:\n{out}"
        );
    }

    #[test]
    fn host_button_part_style_reaches_modifier_and_label_text() {
        let m = component(
            "RatingControls",
            vec![slot("again-label", SlotType::Text, true)],
            vec![emit_decl("onAgain", vec![])],
        );
        let l = layout(
            "RatingControls",
            styled_node(
                "HostButton",
                "rating-again",
                vec![
                    slot_prop("label", "again-label"),
                    LayoutProp {
                        name: "onClick".into(),
                        value: LayoutPropValue::EmitRef("onAgain".into()),
                    },
                ],
                vec![],
            ),
        );
        let s = style_def(
            "RatingControls",
            vec![part(
                "rating-again",
                vec![
                    sprop("background", "#f87171"),
                    sprop("border-width", "1"),
                    sprop("border-color", "#991b1b"),
                    sprop("color", "#1a1a2e"),
                    sprop("padding", "8"),
                ],
                vec![],
            )],
        );
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        // A Button receives its background through `buttonColors`, not the
        // modifier -- Material paints its own container over the modifier,
        // so the authored colour would reach the source and not the screen
        // (#14912).
        // ...and keeps it when disabled: Material's default disabled colour
        // is `onSurface` at 12% over a light surface, near-white on a dark app.
        assert!(
            out.contains(
                "ButtonDefaults.buttonColors(backgroundColor = Color(0xFFF87171), disabledBackgroundColor = Color(0xFFF87171))"
            ),
            "got:\n{out}"
        );
        // ...and no Material drop shadow: the look is authored.
        assert!(out.contains("elevation = null,"), "got:\n{out}");
        assert!(
            !out.contains(".background(Color(0xFFF87171))"),
            "the inert modifier background must be removed, not left beside \
             the working one:\n{out}"
        );
        assert!(
            out.contains(".border(1.dp, Color(0xFF991B1B))"),
            "got:\n{out}"
        );
        assert!(out.contains(".padding(8.dp)"), "got:\n{out}");
        assert!(
            out.contains("Text(againLabel, color = Color(0xFF1A1A2E))"),
            "got:\n{out}"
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
        let l = layout(
            "VariantButton",
            styled_node(
                "Column",
                "shell",
                vec![],
                vec![styled_node(
                    "HostButton",
                    "button",
                    vec![
                        LayoutProp {
                            name: "label".to_string(),
                            value: LayoutPropValue::String("Delete".to_string()),
                        },
                        expr_prop("state-when-selected", "( selected )"),
                    ],
                    vec![],
                )],
            ),
        );
        let s = style_def(
            "VariantButton",
            vec![
                part(
                    "shell",
                    vec![sprop("background", "#222222")],
                    vec![StateStyle {
                        slot: Some("variant".to_string()),
                        slot_is_bool: false,
                        state: "danger".to_string(),
                        transitions: vec![],
                        props: vec![sprop("background", "#333333")],
                    }],
                ),
                part(
                    "button",
                    vec![
                        sprop("background", "#111111"),
                        sprop("padding", "8px"),
                        sprop("font-size", "14px"),
                    ],
                    // Reverse authored state order deliberately. UI49 ordering
                    // comes from the model slots: variant, then size.
                    vec![
                        StateStyle {
                            slot: Some("size".to_string()),
                            slot_is_bool: false,
                            state: "compact".to_string(),
                            transitions: vec![],
                            props: vec![
                                sprop("background", "#ffaa00"),
                                sprop("padding", "6px"),
                                sprop("font-size", "13px"),
                            ],
                        },
                        StateStyle {
                            slot: Some("variant".to_string()),
                            slot_is_bool: false,
                            state: "danger".to_string(),
                            transitions: vec![],
                            props: vec![sprop("background", "#dc3545")],
                        },
                        StateStyle {
                            slot: None,
                            slot_is_bool: false,
                            state: "selected".to_string(),
                            transitions: vec![],
                            props: vec![sprop("background", "#ffffff")],
                        },
                    ],
                ),
            ],
        );

        let out = from_pipeline(&m, &l, &s).expect("emit ok").output;
        assert!(
            out.contains("variant: String"),
            "style-only variant missing:\n{out}"
        );
        assert!(
            out.contains("size: String"),
            "style-only size missing:\n{out}"
        );
        // The state-layer chain is MOVED into `buttonColors` verbatim, not
        // re-derived, so this asserts the same expression it always did --
        // only the channel carrying it changed (#14912).
        let chain = "if (_mosaicTruthy(( selected ))) Color(0xFFFFFFFF) else if (size == \"compact\") Color(0xFFFFAA00) else if (variant == \"danger\") Color(0xFFDC3545) else Color(0xFF111111)";
        assert!(
            out.contains(&format!(
                "ButtonDefaults.buttonColors(backgroundColor = {chain}, disabledBackgroundColor = {chain})"
            )),
            "model slot order or conditional style is wrong:\n{out}"
        );
        assert!(
            out.contains(".padding((if (size == \"compact\") 6 else 8).dp)"),
            "layered padding did not retain a Dp type:\n{out}"
        );
        assert!(
            out.contains("fontSize = (if (size == \"compact\") 13 else 14).sp"),
            "layered font size did not retain a TextUnit type:\n{out}"
        );
        assert!(
            out.contains(
                ".background(if (variant == \"danger\") Color(0xFF333333) else Color(0xFF222222))"
            ),
            "generic container did not receive its slot-owned state:\n{out}"
        );
        assert!(
            out.contains(".testTag(\"button\")"),
            "specialized HostButton lost its part marker:\n{out}"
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
        let l = layout(
            "ListGroup",
            node(
                "Column",
                vec![],
                vec![node(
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
                    vec![node(
                        "HostButton",
                        vec![
                            LayoutProp {
                                name: "label".into(),
                                value: LayoutPropValue::Keyword("item".into()),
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
            out.contains("val i: Double = _kotlinIdxi.toDouble()"),
            "expected numeric For index binding, got:\n{out}"
        );
        assert!(
            out.contains("dispatch(ListGroupEvent.Select(i))"),
            "expected HostButton to dispatch index payload, got:\n{out}"
        );
        assert!(
            out.contains("Text(text = item)"),
            "expected HostButton label to use For item binding, got:\n{out}"
        );
    }

    /// UI29-2 §2.1.1: a `HostCheckbox` in a `For` whose `onToggle` targets
    /// `( index : number )` dispatches the row index, like a `HostButton` —
    /// never the toggled Boolean, which could not say which row changed.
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
        let l = layout(
            "Checklist",
            node(
                "Column",
                vec![],
                vec![node(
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
                    vec![node(
                        "HostCheckbox",
                        vec![
                            LayoutProp {
                                name: "checked".into(),
                                value: LayoutPropValue::Expr("item".into()),
                            },
                            LayoutProp {
                                name: "label".into(),
                                value: LayoutPropValue::Keyword("item".into()),
                            },
                            LayoutProp {
                                name: "onToggle".into(),
                                value: LayoutPropValue::EmitRef("onToggle".into()),
                            },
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
            out.contains("checked = _mosaicTruthy(item),"),
            "expected the row expression to drive the box by truthiness, got:\n{out}"
        );
        assert!(
            out.contains("onCheckedChange = { _ -> dispatch(ChecklistEvent.Toggle(i)) },"),
            "expected the checkbox to dispatch the row index, got:\n{out}"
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
        let l = layout(
            "SelectMenu",
            node(
                "Column",
                vec![],
                vec![node(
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
                    vec![node(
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
            out.contains("dispatch(SelectMenuEvent.Change(option))"),
            "expected HostButton to dispatch item payload, got:\n{out}"
        );
        assert!(
            out.contains("Text(text = option)"),
            "expected HostButton label to use For item binding, got:\n{out}"
        );
    }

    #[test]
    fn host_number_input_dispatches_numeric_payload() {
        let m = component(
            "DeckOptions",
            vec![slot("new-cards", SlotType::Number, true)],
            vec![emit_decl(
                "onNewCardsChange",
                vec![param("value", EmitPayloadType::Number)],
            )],
        );
        let l = layout(
            "DeckOptions",
            node(
                "HostNumberInput",
                vec![
                    LayoutProp {
                        name: "value".into(),
                        value: LayoutPropValue::SlotRef("new-cards".into()),
                    },
                    LayoutProp {
                        name: "placeholder".into(),
                        value: LayoutPropValue::String("20".into()),
                    },
                    LayoutProp {
                        name: "disabled".into(),
                        value: LayoutPropValue::Keyword("false".into()),
                    },
                    LayoutProp {
                        name: "onChange".into(),
                        value: LayoutPropValue::EmitRef("onNewCardsChange".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("DeckOptions"))
            .unwrap()
            .output;
        assert!(out.contains("import androidx.compose.material.TextField"));
        assert!(out.contains("import androidx.compose.ui.text.input.KeyboardType"));
        assert!(out.contains("TextField("));
        assert!(out.contains("value = newCards.toString(),"));
        assert!(out.contains(
            "onValueChange = { v -> dispatch(DeckOptionsEvent.NewCardsChange(v.toDoubleOrNull() ?: 0.0)) },"
        ));
        assert!(
            out.contains("keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),")
        );
        // `BasicTextField`, not Material's `TextField` (280x56dp minimum and
        // its own container). A number's text is never empty, so the Material
        // `placeholder` could never show; it is no longer emitted.
        assert!(out.contains("BasicTextField("), "{out}");
        assert!(!out.contains("placeholder ="), "{out}");
        assert!(out.contains("enabled = true,"));
    }

    /// EM-14 / UI29 §2 — Compose lowers no `placeholder` on a number field,
    /// literal or bound, and that is a recorded decision, not a drop: the
    /// field's text is always the bound number's `toString()`, so it is never
    /// empty and a placeholder has no state in which to show. The
    /// `toString()` is asserted here because it is the whole premise; if the
    /// field ever gains an empty state, the placeholder must be lowered.
    #[test]
    fn host_number_input_placeholder_is_omitted_because_the_text_is_never_empty() {
        let m = component(
            "X",
            vec![
                slot("value", SlotType::Number, true),
                slot("placeholder", SlotType::Text, false),
            ],
            vec![],
        );
        for (value, expected_text) in [
            (Some("value"), "value = value.toString(),"),
            (None, "value = 0.0.toString(),"),
        ] {
            let mut props = vec![LayoutProp {
                name: "placeholder".into(),
                value: LayoutPropValue::SlotRef("placeholder".into()),
            }];
            if let Some(slot) = value {
                props.push(LayoutProp {
                    name: "value".into(),
                    value: LayoutPropValue::SlotRef(slot.into()),
                });
            }
            let l = layout("X", node("HostNumberInput", props, vec![]));
            let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
            assert!(out.contains(expected_text), "expected `{expected_text}` in:\n{out}");
            assert!(!out.contains("placeholder ="), "{out}");
        }
    }

    #[test]
    fn host_slider_lowers_range_steps_and_numeric_events() {
        let m = component(
            "Volume",
            vec![
                slot("value", SlotType::Number, true),
                slot("locked", SlotType::Bool, true),
                slot("label", SlotType::Text, true),
                slot("step", SlotType::Number, true),
            ],
            vec![
                emit_decl(
                    "onVolumeChange",
                    vec![param("value", EmitPayloadType::Number)],
                ),
                emit_decl(
                    "onVolumeCommit",
                    vec![param("value", EmitPayloadType::Number)],
                ),
            ],
        );
        let l = layout(
            "Volume",
            node(
                "HostSlider",
                vec![
                    slot_prop("value", "value"),
                    LayoutProp {
                        name: "min".into(),
                        value: LayoutPropValue::Number(0.0),
                    },
                    LayoutProp {
                        name: "max".into(),
                        value: LayoutPropValue::Number(100.0),
                    },
                    slot_prop("step", "step"),
                    slot_prop("disabled", "locked"),
                    slot_prop("a11y-label", "label"),
                    LayoutProp {
                        name: "onChange".into(),
                        value: LayoutPropValue::EmitRef("onVolumeChange".into()),
                    },
                    LayoutProp {
                        name: "onCommit".into(),
                        value: LayoutPropValue::EmitRef("onVolumeCommit".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Volume"))
            .expect("emit native Compose slider")
            .output;

        assert!(out.contains("import androidx.compose.material.Slider"));
        assert!(out.contains("import androidx.compose.runtime.mutableFloatStateOf"));
        assert!(out.contains("private fun _mosaicHostSlider("));
        assert!(out.contains("onValueChangeFinished?.invoke(liveValue.toDouble())"));
        assert!(out.contains("Slider("));
        assert!(out.contains("value = (value).toDouble(),"));
        assert!(
            out.contains("onValueChange = { value -> dispatch(VolumeEvent.VolumeChange(value)) },")
        );
        assert!(out.contains(
            "onValueChangeFinished = { value -> dispatch(VolumeEvent.VolumeCommit(value)) },"
        ));
        assert!(out.contains("enabled = !_mosaicTruthy(locked),"));
        assert!(out.contains("modifier = Modifier.semantics { contentDescription = label },"));
        assert!(out.contains("valueRange = (0).toFloat()..(100).toFloat(),"));
        assert!(out.contains("import kotlin.math.roundToInt"));
        assert!(out.contains("if ((step).toDouble() > 0.0)"));
        assert!(out.contains("/ (step).toDouble()).roundToInt() - 1"));
    }

    #[test]
    fn host_slider_step_zero_is_continuous_and_change_can_be_unbound() {
        let m = component("Opacity", vec![], vec![]);
        let l = layout(
            "Opacity",
            node(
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
            .expect("emit continuous Compose slider")
            .output;

        assert!(out.contains("value = (0.5).toDouble(),"));
        assert!(out.contains("valueRange = (0).toFloat()..(1).toFloat(),"));
        assert!(out.contains("steps = 0,"));
        assert!(out.contains("modifier = Modifier.semantics { contentDescription = \"Opacity\" },"));
        assert!(!out.contains("onValueChange = { value ->"));
        assert!(!out.contains("onValueChangeFinished = { value ->"));
    }

    #[test]
    fn host_checkbox_dispatches_checked_payload_with_label() {
        let m = component(
            "DeckOptions",
            vec![
                slot("bury-new-label", SlotType::Text, true),
                slot("bury-new-value", SlotType::Bool, true),
            ],
            vec![emit_decl(
                "onBuryNewSiblingsChange",
                vec![param("checked", EmitPayloadType::Bool)],
            )],
        );
        let l = layout(
            "DeckOptions",
            node(
                "HostCheckbox",
                vec![
                    LayoutProp {
                        name: "label".into(),
                        value: LayoutPropValue::SlotRef("bury-new-label".into()),
                    },
                    LayoutProp {
                        name: "checked".into(),
                        value: LayoutPropValue::SlotRef("bury-new-value".into()),
                    },
                    LayoutProp {
                        name: "disabled".into(),
                        value: LayoutPropValue::Keyword("false".into()),
                    },
                    LayoutProp {
                        name: "onToggle".into(),
                        value: LayoutPropValue::EmitRef("onBuryNewSiblingsChange".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("DeckOptions"))
            .unwrap()
            .output;
        assert!(out.contains("import androidx.compose.material.Checkbox"));
        assert!(out.contains(
            "Row(modifier = Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {"
        ), "the label is centred on the control:\n{out}");
        assert!(out.contains("Checkbox("));
        assert!(out.contains("checked = _mosaicTruthy(buryNewValue),"));
        assert!(out.contains(
            "onCheckedChange = { checked -> dispatch(DeckOptionsEvent.BuryNewSiblingsChange(checked)) },"
        ));
        assert!(out.contains("enabled = true,"));
        assert!(out.contains("Text(text = buryNewLabel)"));
    }

    /// #13006 — `indeterminate: true` swaps `Checkbox` for
    /// `TriStateCheckbox`, with `state =` reflecting the always-mixed
    /// condition and `onClick` resolving out of mixed on click.
    #[test]
    fn host_checkbox_indeterminate_true_emits_tri_state_checkbox() {
        let m = component(
            "Tri",
            vec![slot("done", SlotType::Bool, true)],
            vec![emit_decl("onChange", vec![param("checked", EmitPayloadType::Bool)])],
        );
        let l = layout(
            "Tri",
            node(
                "HostCheckbox",
                vec![
                    LayoutProp {
                        name: "checked".into(),
                        value: LayoutPropValue::SlotRef("done".into()),
                    },
                    LayoutProp {
                        name: "indeterminate".into(),
                        value: LayoutPropValue::Keyword("true".into()),
                    },
                    LayoutProp {
                        name: "onToggle".into(),
                        value: LayoutPropValue::EmitRef("onChange".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Tri")).unwrap().output;
        assert!(out.contains("import androidx.compose.material.TriStateCheckbox"));
        assert!(out.contains("import androidx.compose.ui.state.ToggleableState"));
        assert!(out.contains("TriStateCheckbox(\n"), "expected TriStateCheckbox(, got:\n{out}");
        assert!(out.contains(
            "state = if (true) ToggleableState.Indeterminate else if (_mosaicTruthy(done)) ToggleableState.On else ToggleableState.Off,"
        ));
        assert!(out.contains(
            "onClick = { dispatch(TriEvent.Change((if (true) ToggleableState.Indeterminate else if (_mosaicTruthy(done)) ToggleableState.On else ToggleableState.Off) != ToggleableState.On)) },"
        ));
    }

    /// #13006 — `indeterminate: slot: mixed` also routes to
    /// `TriStateCheckbox`, with the runtime slot deciding the state.
    #[test]
    fn host_checkbox_indeterminate_slot_emits_tri_state_checkbox() {
        let m = component(
            "Tri",
            vec![
                slot("done", SlotType::Bool, true),
                slot("mixed", SlotType::Bool, true),
            ],
            vec![],
        );
        let l = layout(
            "Tri",
            node(
                "HostCheckbox",
                vec![
                    LayoutProp {
                        name: "checked".into(),
                        value: LayoutPropValue::SlotRef("done".into()),
                    },
                    LayoutProp {
                        name: "indeterminate".into(),
                        value: LayoutPropValue::SlotRef("mixed".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Tri")).unwrap().output;
        assert!(out.contains(
            "state = if (_mosaicTruthy(mixed)) ToggleableState.Indeterminate else if (_mosaicTruthy(done)) ToggleableState.On else ToggleableState.Off,"
        ));
    }

    /// #13006 — `indeterminate: false` (the explicit opt-out) keeps the
    /// plain two-state `Checkbox` unchanged — no `TriStateCheckbox`
    /// import, no `ToggleableState` import.
    #[test]
    fn host_checkbox_indeterminate_false_keeps_plain_checkbox() {
        let m = component("Tri", vec![slot("done", SlotType::Bool, true)], vec![]);
        let l = layout(
            "Tri",
            node(
                "HostCheckbox",
                vec![
                    LayoutProp {
                        name: "checked".into(),
                        value: LayoutPropValue::SlotRef("done".into()),
                    },
                    LayoutProp {
                        name: "indeterminate".into(),
                        value: LayoutPropValue::Keyword("false".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Tri")).unwrap().output;
        assert!(!out.contains("TriStateCheckbox"), "expected no TriStateCheckbox, got:\n{out}");
        assert!(
            !out.contains("import androidx.compose.ui.state.ToggleableState"),
            "expected no ToggleableState import, got:\n{out}"
        );
        assert!(out.contains("checked = _mosaicTruthy(done),"));
    }

    #[test]
    fn host_radio_dispatches_text_payload_with_label() {
        let m = component(
            "DeckOptions",
            vec![
                slot("suspend-label", SlotType::Text, true),
                slot("suspend-selected", SlotType::Bool, true),
            ],
            vec![emit_decl(
                "onLeechActionChange",
                vec![param("value", EmitPayloadType::Text)],
            )],
        );
        let l = layout(
            "DeckOptions",
            node(
                "HostRadio",
                vec![
                    LayoutProp {
                        name: "label".into(),
                        value: LayoutPropValue::SlotRef("suspend-label".into()),
                    },
                    LayoutProp {
                        name: "checked".into(),
                        value: LayoutPropValue::SlotRef("suspend-selected".into()),
                    },
                    LayoutProp {
                        name: "value".into(),
                        value: LayoutPropValue::String("suspend".into()),
                    },
                    LayoutProp {
                        name: "group".into(),
                        value: LayoutPropValue::String("leech-action".into()),
                    },
                    LayoutProp {
                        name: "disabled".into(),
                        value: LayoutPropValue::Keyword("false".into()),
                    },
                    LayoutProp {
                        name: "onSelect".into(),
                        value: LayoutPropValue::EmitRef("onLeechActionChange".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("DeckOptions"))
            .unwrap()
            .output;
        assert!(out.contains("import androidx.compose.material.RadioButton"));
        assert!(out.contains(
            "Row(modifier = Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {"
        ), "the label is centred on the control:\n{out}");
        assert!(out.contains("RadioButton("));
        assert!(out.contains("selected = _mosaicTruthy(suspendSelected),"));
        assert!(out
            .contains("onClick = { dispatch(DeckOptionsEvent.LeechActionChange(\"suspend\")) },"));
        assert!(out.contains("enabled = true,"));
        assert!(out.contains("Text(text = suspendLabel)"));
    }

    fn radio_prop(part: &str, group: &str, checked_slot: &str, value: &str) -> LayoutNode {
        styled_node(
            "HostRadio",
            part,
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

    /// #13007 — a `Row` holding 2+ `HostRadio` siblings sharing a
    /// literal `group:` value gets `.selectableGroup()` on its own
    /// modifier chain, matching real usage
    /// (`mosaic-pkg-deck-options`'s leech-action radios).
    #[test]
    fn container_with_shared_radio_group_gets_selectable_group_modifier() {
        let m = component(
            "X",
            vec![
                slot("suspend-selected", SlotType::Bool, true),
                slot("tag-only-selected", SlotType::Bool, true),
            ],
            vec![],
        );
        let radio1 = radio_prop("suspend", "leech-action", "suspend-selected", "suspend");
        let radio2 = radio_prop("tag-only", "leech-action", "tag-only-selected", "tag-only");
        let l = layout("X", node("Row", vec![], vec![radio1, radio2]));
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            out.contains(".selectableGroup()"),
            "expected .selectableGroup() on the shared container, got:\n{out}"
        );
        assert!(
            out.contains("import androidx.compose.foundation.selection.selectableGroup"),
            "expected the selectableGroup import, got:\n{out}"
        );
    }

    /// #13007 — the fix also applies when radios are nested one level
    /// deeper than the layout root (Column > Row > HostRadio×2),
    /// matching the real `mosaic-pkg-deck-options` shape exactly (a
    /// root-level Row/Column with >1 children takes a different,
    /// root-splitting code path than a nested one — both need the fix).
    #[test]
    fn nested_shared_radio_group_gets_selectable_group_modifier() {
        let m = component(
            "X",
            vec![
                slot("suspend-selected", SlotType::Bool, true),
                slot("tag-only-selected", SlotType::Bool, true),
            ],
            vec![],
        );
        let radio1 = radio_prop("suspend", "leech-action", "suspend-selected", "suspend");
        let radio2 = radio_prop("tag-only", "leech-action", "tag-only-selected", "tag-only");
        let inner_row = node("Row", vec![], vec![radio1, radio2]);
        let l = layout("X", node("Column", vec![], vec![inner_row]));
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            out.contains(".selectableGroup()"),
            "expected .selectableGroup() on the nested shared container, got:\n{out}"
        );
    }

    /// #13007 — a single `HostRadio` (no same-group sibling) never gets
    /// `.selectableGroup()` — there's nothing to group.
    #[test]
    fn container_with_lone_radio_gets_no_selectable_group_modifier() {
        let m = component("X", vec![slot("selected", SlotType::Bool, true)], vec![]);
        let radio = radio_prop("only", "leech-action", "selected", "only");
        let l = layout("X", node("Row", vec![], vec![radio]));
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            !out.contains("selectableGroup"),
            "expected no selectableGroup (or its import) for a lone radio, got:\n{out}"
        );
    }

    /// #13007 — two radios with *different* literal `group:` values in
    /// the same container are NOT treated as one shared group.
    #[test]
    fn container_with_two_distinct_radio_groups_gets_no_selectable_group_modifier() {
        let m = component(
            "X",
            vec![
                slot("a-selected", SlotType::Bool, true),
                slot("b-selected", SlotType::Bool, true),
            ],
            vec![],
        );
        let radio1 = radio_prop("a", "group-a", "a-selected", "a");
        let radio2 = radio_prop("b", "group-b", "b-selected", "b");
        let l = layout("X", node("Row", vec![], vec![radio1, radio2]));
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            !out.contains("selectableGroup"),
            "expected no selectableGroup across two distinct groups, got:\n{out}"
        );
    }

    #[test]
    fn navigation_split_lowers_to_native_adaptive_compose_container() {
        let m = component("Shell", vec![], vec![]);
        let pane = node(
            "Text",
            vec![LayoutProp {
                name: "content".into(),
                value: LayoutPropValue::String("Pane".into()),
            }],
            vec![],
        );
        let detail = node(
            "Text",
            vec![LayoutProp {
                name: "content".into(),
                value: LayoutPropValue::String("Detail".into()),
            }],
            vec![],
        );
        let l = layout(
            "Shell",
            styled_node(
                "HostNavigationSplit",
                "app-shell",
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
                vec![pane, detail],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Shell"))
            .unwrap()
            .output;

        assert!(out.contains("NavigationSuiteScaffoldLayout("), "{out}");
        assert!(out.contains("navigationSuite = {"), "{out}");
        assert!(out.contains(".width(236.dp)"), "{out}");
        assert!(
            out.contains(".semantics { contentDescription = \"Projects\" }"),
            "{out}"
        );
        assert!(out.contains("Modifier.fillMaxSize().testTag(\"app-shell\")"));
        assert!(!out.contains("layoutType = NavigationSuiteType.NavigationDrawer"));
        assert!(
            out.find("Text(text = \"Pane\")").unwrap()
                < out.find("Text(text = \"Detail\")").unwrap()
        );
        assert!(out.contains("ExperimentalMaterial3AdaptiveNavigationSuiteApi::class"));
        assert!(out.contains("import androidx.compose.material3.adaptive.navigationsuite.NavigationSuiteScaffoldLayout"));
    }

    /// A field's placeholder wears the field's text style, colour dimmed to
    /// 60% like a browser's `::placeholder`; an unstyled field keeps the
    /// plain `Text(text = …)`.
    #[test]
    fn placeholder_wears_the_fields_text_style_dimmed() {
        let m = component("Form", vec![slot("draft", SlotType::Text, true)], vec![]);
        let input = |part: &str| {
            styled_node(
                "HostInput",
                part,
                vec![
                    slot_prop("value", "draft"),
                    LayoutProp {
                        name: "placeholder".into(),
                        value: LayoutPropValue::String(format!("{part} hint")),
                    },
                ],
                vec![],
            )
        };
        let l = layout("Form", node("Column", vec![], vec![input("styled"), input("plain")]));
        let style = style_def(
            "Form",
            vec![part(
                "styled",
                vec![sprop("color", "#f1ebe1"), sprop("font-size", "14")],
                vec![],
            )],
        );
        let out = from_pipeline(&m, &l, &style).unwrap().output;
        let line = |needle: &str| out.lines().find(|l| l.contains(needle)).unwrap().to_string();
        let styled = line("\"styled hint\"");
        assert!(styled.contains("color = (Color(0xFFF1EBE1)).copy(alpha = 0.6f)"), "{styled}");
        assert!(styled.contains("fontSize = 14.sp"), "{styled}");
        assert!(out.contains("Text(text = \"plain hint\")"), "{out}");
    }

    /// The split wears its OWN part style (#14798): Trestle's `app-shell`
    /// background reaches the Box, and its `color` becomes the default text
    /// colour of both the pane and the detail, so an unstyled label is not
    /// Material's black on a dark window.
    #[test]
    fn navigation_split_wears_its_part_style_and_hands_text_colour_down() {
        let m = component("Shell", vec![], vec![]);
        let text = |content: &str| {
            node(
                "Text",
                vec![LayoutProp {
                    name: "content".into(),
                    value: LayoutPropValue::String(content.into()),
                }],
                vec![],
            )
        };
        let l = layout(
            "Shell",
            styled_node(
                "HostNavigationSplit",
                "app-shell",
                vec![],
                vec![text("Pane"), text("Detail")],
            ),
        );
        let style = style_def(
            "Shell",
            vec![part(
                "app-shell",
                vec![sprop("background", "#1a1714"), sprop("color", "#f1ebe1")],
                vec![],
            )],
        );
        let out = from_pipeline(&m, &l, &style).unwrap().output;
        let open = out.find("Box(modifier = Modifier.fillMaxSize()").expect("the split's Box");
        let tag = out[open..].find(".testTag(\"app-shell\")").expect("its tag") + open;
        assert!(
            out[open..tag].contains(".background(Color(0xFF1A1714))"),
            "{}",
            &out[open..tag + 30]
        );
        for label in ["\"Pane\"", "\"Detail\""] {
            let line = out.lines().find(|l| l.contains(label)).unwrap();
            assert!(line.contains("color = Color(0xFFF1EBE1)"), "{line}");
        }
    }

    #[test]
    fn navigation_split_never_pins_a_leading_navigation_drawer() {
        let m = component("Shell", vec![slot("title", SlotType::Text, true)], vec![]);
        let l = layout(
            "Shell",
            node(
                "HostNavigationSplit",
                vec![
                    slot_prop("pane-title", "title"),
                    LayoutProp {
                        name: "collapse".into(),
                        value: LayoutPropValue::Keyword("never".into()),
                    },
                ],
                vec![
                    node("Column", vec![], vec![]),
                    node("Column", vec![], vec![]),
                ],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Shell"))
            .unwrap()
            .output;

        assert!(out.contains("layoutType = NavigationSuiteType.NavigationDrawer,"));
        assert!(out.contains(".semantics { contentDescription = title }"));
    }

    #[test]
    fn spinner_icon_uses_native_progress_with_style_and_accessible_default() {
        let m = component("Spinner", vec![], vec![]);
        let l = layout(
            "Spinner",
            styled_node(
                "Icon",
                "spinner-glyph",
                vec![LayoutProp {
                    name: "glyph".into(),
                    value: LayoutPropValue::String("spinner".into()),
                }],
                vec![],
            ),
        );
        let s = style_def(
            "Spinner",
            vec![part(
                "spinner-glyph",
                vec![sprop("color", "#0d6efd"), sprop("font-size", "24")],
                vec![],
            )],
        );
        let out = from_pipeline(&m, &l, &s).unwrap().output;

        assert!(out.contains("import androidx.compose.material.CircularProgressIndicator"));
        assert!(out.contains("if (glyph.trim().equals(\"spinner\", ignoreCase = true))"));
        assert!(out.contains("modifier = modifier.semantics { contentDescription = description }"));
        assert!(out.contains("glyph = \"spinner\","));
        assert!(out.contains("description = \"Loading\","));
        assert!(out.contains(
            "modifier = Modifier.testTag(\"spinner-glyph\").width((24).dp).height((24).dp),"
        ));
        assert!(out.contains("tint = Color(0xFF0D6EFD),"));
        assert!(out.contains("fontSize = (24).sp,"));
    }

    /// #13176 — literal `value:` and a sized `ring-circle` part lower to a
    /// determinate `CircularProgressIndicator` with a `.width().height()`
    /// modifier chain, no `.semantics` suffix since no `a11y-label` is set.
    #[test]
    fn host_progress_ring_lowers_to_determinate_progress_indicator() {
        let m = component("Ring", vec![], vec![]);
        let l = layout(
            "Ring",
            styled_node(
                "HostProgressRing",
                "ring-circle",
                vec![LayoutProp {
                    name: "value".into(),
                    value: LayoutPropValue::Number(42.0),
                }],
                vec![],
            ),
        );
        let s = style_def(
            "Ring",
            vec![part(
                "ring-circle",
                vec![sprop("width", "34px"), sprop("height", "34px")],
                vec![],
            )],
        );
        let out = from_pipeline(&m, &l, &s).unwrap().output;

        assert!(out.contains("import androidx.compose.material.CircularProgressIndicator"));
        assert!(out.contains("CircularProgressIndicator("));
        assert!(out.contains("progress = (42).toFloat() / 100f,"));
        assert!(out.contains(".width(34.dp)"));
        assert!(out.contains(".height(34.dp)"));
        assert!(
            !out.contains(".semantics {"),
            "no a11y-label was set, so no .semantics suffix should be emitted, got:\n{out}"
        );
    }

    /// #13176 — `value:` MUST support live `SlotRef` binding from day one
    /// (unlike `Path`'s geometry props): the whole point is rendering a
    /// live `ring-percent-value`.
    #[test]
    fn host_progress_ring_value_accepts_slot_binding() {
        let m = component("Ring", vec![slot("percent", SlotType::Number, true)], vec![]);
        let l = layout(
            "Ring",
            node(
                "HostProgressRing",
                vec![slot_prop("value", "percent")],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Ring")).unwrap().output;
        assert!(out.contains("progress = (percent).toFloat() / 100f,"));
    }

    #[test]
    fn host_progress_ring_missing_value_is_a_clear_error() {
        let m = component("Ring", vec![], vec![]);
        let l = layout("Ring", node("HostProgressRing", vec![], vec![]));
        let err = from_pipeline(&m, &l, &empty_style("Ring")).unwrap_err();
        assert!(matches!(err, PipelineEmitError::UnknownPrimitive(msg) if msg.contains("value")));
    }

    #[test]
    fn host_progress_ring_a11y_label_lowers_to_content_description() {
        let m = component("Ring", vec![], vec![]);
        let l = layout(
            "Ring",
            node(
                "HostProgressRing",
                vec![
                    LayoutProp {
                        name: "value".into(),
                        value: LayoutPropValue::Number(75.0),
                    },
                    LayoutProp {
                        name: "a11y-label".into(),
                        value: LayoutPropValue::String("Workspace progress".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Ring")).unwrap().output;
        assert!(out.contains("import androidx.compose.ui.semantics.semantics"));
        assert!(out.contains(
            "modifier = Modifier.semantics { contentDescription = \"Workspace progress\" },"
        ));
    }

    /// A component using `HostProgressRing` without any `Icon` must still
    /// get the `CircularProgressIndicator` import — it was previously
    /// gated only behind `uses_icon`.
    #[test]
    fn host_progress_ring_without_icon_still_imports_circular_progress_indicator() {
        let m = component("Ring", vec![], vec![]);
        let l = layout(
            "Ring",
            node(
                "HostProgressRing",
                vec![LayoutProp {
                    name: "value".into(),
                    value: LayoutPropValue::Number(10.0),
                }],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Ring")).unwrap().output;
        assert!(out.contains("import androidx.compose.material.CircularProgressIndicator"));
        assert!(
            !out.contains("import androidx.compose.material.LocalContentColor"),
            "LocalContentColor is Icon-spinner-specific and unneeded here, got:\n{out}"
        );
    }

    /// A layout using neither `Icon` nor `HostProgressRing` must not pay
    /// for the `CircularProgressIndicator` import.
    #[test]
    fn layout_without_icon_or_progress_ring_gets_no_circular_progress_import() {
        let m = component("X", vec![], vec![]);
        let l = layout("X", node("Box", vec![], vec![]));
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(!out.contains("import androidx.compose.material.CircularProgressIndicator"));
    }

    #[test]
    fn icon_maps_common_literal_to_dependency_free_native_glyph() {
        let m = component("SettingsIcon", vec![], vec![]);
        let l = layout(
            "SettingsIcon",
            node(
                "Icon",
                vec![LayoutProp {
                    name: "glyph".into(),
                    value: LayoutPropValue::String("settings".into()),
                }],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("SettingsIcon"))
            .unwrap()
            .output;

        assert!(out.contains("import androidx.compose.material.LocalContentColor"));
        assert!(out.contains("\"settings\", \"gear\" -> \"⚙\""));
        assert!(out.contains("glyph = \"settings\","));
        assert!(out.contains("description = \"settings\","));
    }

    #[test]
    fn icon_accepts_runtime_glyph_and_accessibility_label_slots() {
        let m = component(
            "DynamicIcon",
            vec![
                slot("glyph", SlotType::Text, true),
                slot("label", SlotType::Text, true),
            ],
            vec![],
        );
        let l = layout(
            "DynamicIcon",
            node(
                "Icon",
                vec![
                    slot_prop("glyph", "glyph"),
                    slot_prop("aria-label", "label"),
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("DynamicIcon"))
            .unwrap()
            .output;

        assert!(out.contains("glyph = glyph,"));
        assert!(out.contains("description = label,"));
        assert!(out.contains("text = _mosaicIconGlyph(glyph)"));
        assert!(out.contains("modifier = modifier.semantics { contentDescription = description }"));
    }

    #[test]
    fn host_dialog_uses_native_modal_with_semantic_title_and_children() {
        let m = component(
            "ConfirmDelete",
            vec![
                slot("open", SlotType::Bool, true),
                slot("title", SlotType::Text, true),
            ],
            vec![emit_decl("onClose", vec![])],
        );
        let l = layout(
            "ConfirmDelete",
            styled_node(
                "HostDialog",
                "dialog-shell",
                vec![
                    slot_prop("open", "open"),
                    slot_prop("title", "title"),
                    LayoutProp {
                        name: "onClose".into(),
                        value: LayoutPropValue::EmitRef("onClose".into()),
                    },
                ],
                vec![node(
                    "Text",
                    vec![LayoutProp {
                        name: "content".into(),
                        value: LayoutPropValue::String("This cannot be undone.".into()),
                    }],
                    vec![],
                )],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("ConfirmDelete"))
            .unwrap()
            .output;

        assert!(out.contains("import androidx.compose.ui.window.Dialog"));
        assert!(out.contains("if (_mosaicTruthy(open)) {"));
        assert!(out.contains("Dialog("));
        assert!(out.contains("onDismissRequest = { dispatch(ConfirmDeleteEvent.Close) },"));
        assert!(out.contains("dismissOnBackPress = true,"));
        assert!(out.contains("dismissOnClickOutside = true,"));
        assert!(out.contains("modifier = Modifier.testTag(\"dialog-shell\"),"));
        assert!(out.contains("style = MaterialTheme.typography.h6"));
        assert!(out.contains("Modifier.semantics { heading() }"));
        assert!(out.contains("Text(text = \"This cannot be undone.\")"));
    }

    #[test]
    fn host_dialog_open_event_fires_once_when_overlay_enters_composition() {
        let m = component(
            "Welcome",
            vec![slot("open", SlotType::Bool, true)],
            vec![emit_decl("onOpen", vec![])],
        );
        let l = layout(
            "Welcome",
            node(
                "HostDialog",
                vec![
                    slot_prop("open", "open"),
                    LayoutProp {
                        name: "onOpen".into(),
                        value: LayoutPropValue::EmitRef("onOpen".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Welcome"))
            .unwrap()
            .output;

        assert!(out.contains("import androidx.compose.runtime.LaunchedEffect"));
        assert!(out.contains("LaunchedEffect(Unit) { dispatch(WelcomeEvent.Open) }"));
    }

    #[test]
    fn host_dialog_can_disable_interactive_dismissal() {
        let m = component("Blocking", vec![], vec![]);
        let l = layout(
            "Blocking",
            node(
                "HostDialog",
                vec![LayoutProp {
                    name: "dismiss-on-backdrop".into(),
                    value: LayoutPropValue::Keyword("false".into()),
                }],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Blocking"))
            .unwrap()
            .output;

        assert!(out.contains("dismissOnBackPress = false,"));
        assert!(out.contains("dismissOnClickOutside = false,"));
    }

    #[test]
    fn non_modal_host_dialog_uses_native_popup() {
        let m = component("Inspector", vec![], vec![]);
        let l = layout(
            "Inspector",
            node(
                "HostDialog",
                vec![LayoutProp {
                    name: "modal".into(),
                    value: LayoutPropValue::Keyword("false".into()),
                }],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Inspector"))
            .unwrap()
            .output;

        assert!(out.contains("import androidx.compose.ui.window.Popup"));
        assert!(out.contains("Popup("));
        assert!(out.contains("alignment = Alignment.Center,"));
        assert!(out.contains("focusable = true,"));
    }

    #[test]
    fn host_link_uses_native_url_annotation_and_platform_uri_handler() {
        let m = component("DocsLink", vec![], vec![]);
        let l = layout(
            "DocsLink",
            node(
                "HostLink",
                vec![
                    LayoutProp {
                        name: "href".into(),
                        value: LayoutPropValue::String("https://example.com/docs".into()),
                    },
                    LayoutProp {
                        name: "label".into(),
                        value: LayoutPropValue::String("Read docs".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("DocsLink"))
            .unwrap()
            .output;

        assert!(out.contains("import androidx.compose.ui.text.LinkAnnotation"));
        assert!(out.contains("val uriHandler = LocalUriHandler.current"));
        assert!(out.contains("LinkAnnotation.Url(url = href, styles = linkStyles)"));
        assert!(out.contains("withLink(link) { append(label) }"));
        assert!(out.contains("href = \"https://example.com/docs\","));
        assert!(out.contains("label = \"Read docs\","));
        assert!(out.contains("external = true,"));
    }

    /// #13052: a literal `href` carrying an explicit disallowed URI
    /// scheme is rejected at compile time -- no escaping makes an
    /// unsafe scheme safe.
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
                node(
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
                matches!(err, PipelineEmitError::UnsupportedHostLink(ref reason) if reason.contains(hostile)),
                "expected UnsupportedHostLink naming {hostile:?}, got: {err:?}"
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
                node(
                    "HostLink",
                    vec![LayoutProp {
                        name: "href".into(),
                        value: LayoutPropValue::String(hostile.to_string()),
                    }],
                    vec![],
                ),
            );
            let err = from_pipeline(&m, &l, &empty_style("X")).unwrap_err();
            // Debug-formatted in the error message, so compare against
            // `{hostile:?}` rather than the raw string -- a `\t`/`\n`
            // byte renders as the two-character escape there.
            let needle = format!("{hostile:?}");
            assert!(
                matches!(err, PipelineEmitError::UnsupportedHostLink(ref reason) if reason.contains(&needle)),
                "expected UnsupportedHostLink for whitespace-obscured {hostile:?}, got: {err:?}"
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
                node(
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
                out.contains(&format!("href = \"{safe}\",")),
                "expected {safe:?} to still compile, got:\n{out}"
            );
        }
    }

    /// #13052: the shared `_mosaicHostLink` composable gates
    /// `LinkAnnotation.Url` behind a runtime `_mosaicIsSafeUri(href)`
    /// check, so a slot-bound href (unknown at compile time) can't
    /// reach `uriHandler.openUri` with a disallowed scheme.
    #[test]
    fn host_link_helper_gates_url_annotation_on_runtime_scheme_check() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node(
                "HostLink",
                vec![LayoutProp {
                    name: "href".into(),
                    value: LayoutPropValue::String("https://example.com".into()),
                }],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            out.contains("private fun _mosaicIsSafeUri(raw: String): Boolean"),
            "expected the runtime scheme-check helper, got:\n{out}"
        );
        assert!(
            out.contains("} else if (!_mosaicIsSafeUri(href)) {"),
            "expected LinkAnnotation.Url to be gated on the runtime check, got:\n{out}"
        );
        // Round-2 security-review regression: the runtime helper must
        // strip the FULL C0-control-or-space range before scheme
        // detection, not Kotlin's narrower `isWhitespace`-based
        // `trim()` -- a narrower check misses control bytes like
        // 0x01/0x1B, letting a hidden scheme slip through as "no
        // scheme found."
        assert!(
            out.contains("raw.trim { it.code <= 0x20 }"),
            "expected the full C0-control-or-space range in _mosaicIsSafeUri's normalization, got:\n{out}"
        );
    }

    #[test]
    fn host_link_inside_indexed_for_dispatches_internal_route() {
        let m = component(
            "Breadcrumb",
            vec![slot(
                "crumbs",
                SlotType::List(Box::new(ListInnerType::Text)),
                true,
            )],
            vec![emit_decl(
                "onSelect",
                vec![param("index", EmitPayloadType::Number)],
            )],
        );
        let l = layout(
            "Breadcrumb",
            node(
                "Row",
                vec![],
                vec![node(
                    "For",
                    vec![
                        slot_prop("each", "crumbs"),
                        LayoutProp {
                            name: "as".into(),
                            value: LayoutPropValue::Keyword("crumb".into()),
                        },
                        LayoutProp {
                            name: "index".into(),
                            value: LayoutPropValue::Keyword("i".into()),
                        },
                    ],
                    vec![node(
                        "HostLink",
                        vec![
                            LayoutProp {
                                name: "href".into(),
                                value: LayoutPropValue::String("#".into()),
                            },
                            LayoutProp {
                                name: "label".into(),
                                value: LayoutPropValue::Keyword("crumb".into()),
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
                    )],
                )],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Breadcrumb"))
            .unwrap()
            .output;

        assert!(out.contains("LinkAnnotation.Clickable(tag = href, styles = linkStyles)"));
        assert!(out.contains("label = crumb,"));
        assert!(out.contains("external = false,"));
        assert!(out.contains("onActivate = { dispatch(BreadcrumbEvent.Select(i)) },"));
    }

    #[test]
    fn host_link_external_activation_dispatches_href_then_opens_uri() {
        let m = component(
            "AuditLink",
            vec![slot("href", SlotType::Text, true)],
            vec![emit_decl(
                "onActivate",
                vec![param("href", EmitPayloadType::Text)],
            )],
        );
        let l = layout(
            "AuditLink",
            node(
                "HostLink",
                vec![
                    slot_prop("href", "href"),
                    LayoutProp {
                        name: "label".into(),
                        value: LayoutPropValue::String("Open".into()),
                    },
                    LayoutProp {
                        name: "onActivate".into(),
                        value: LayoutPropValue::EmitRef("onActivate".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("AuditLink"))
            .unwrap()
            .output;

        assert!(out.contains("uriHandler.openUri((annotation as LinkAnnotation.Url).url)"));
        assert!(out.contains("href = href,"));
        assert!(out.contains("onActivate = { dispatch(AuditLinkEvent.Activate(href)) },"));
    }

    #[test]
    fn host_link_rejects_unrepresentable_child_composables() {
        let m = component("IconLink", vec![], vec![]);
        let l = layout(
            "IconLink",
            node(
                "HostLink",
                vec![LayoutProp {
                    name: "href".into(),
                    value: LayoutPropValue::String("/home".into()),
                }],
                vec![node(
                    "Text",
                    vec![LayoutProp {
                        name: "content".into(),
                        value: LayoutPropValue::String("Home".into()),
                    }],
                    vec![],
                )],
            ),
        );

        let err = from_pipeline(&m, &l, &empty_style("IconLink")).unwrap_err();
        assert!(matches!(err, PipelineEmitError::UnsupportedHostLink(_)));
    }

    #[test]
    fn kotlin_string_escapes_dollar_sign() {
        // `$` is Kotlin's string-interpolation sigil.  An unescaped
        // `$dispatch` inside the emitted Composable would dereference
        // the `dispatch` lambda from lexical scope.  Verify the
        // escape ships.
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node(
                "Text",
                vec![LayoutProp {
                    name: "content".into(),
                    value: LayoutPropValue::String("$dispatch".into()),
                }],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            out.contains("Text(text = \"\\$dispatch\")"),
            "expected escaped dollar sign, got:\n{out}"
        );
    }

    #[test]
    fn kotlin_string_escapes_newlines() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node(
                "Text",
                vec![LayoutProp {
                    name: "content".into(),
                    value: LayoutPropValue::String("line1\nline2".into()),
                }],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            out.contains("Text(text = \"line1\\nline2\")"),
            "expected escaped newline, got:\n{out}"
        );
    }

    /// A bare NAME in `content:` reads the variable it names, never `""`.
    ///
    /// | authored                      | bound by          | emitted                     |
    /// |-------------------------------|-------------------|-----------------------------|
    /// | `For (…, as: row-item)` body  | lambda parameter  | `Text(text = "$rowItem")`     |
    /// | `content: display-name`       | the slot param    | `Text(text = "$displayName")` |
    ///
    /// Before the fix both fell through to `Text(text = "")`, so every row
    /// of a list was blank on Android.
    #[test]
    fn text_content_bare_name_reads_the_variable() {
        let bare_text = |name: &str| {
            node(
                "Text",
                vec![LayoutProp {
                    name: "content".into(),
                    value: LayoutPropValue::Keyword(name.into()),
                }],
                vec![],
            )
        };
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
            node(
                "Column",
                vec![],
                vec![
                    bare_text("display-name"),
                    node(
                        "For",
                        vec![
                            LayoutProp {
                                name: "each".into(),
                                value: LayoutPropValue::SlotRef("rows".into()),
                            },
                            LayoutProp {
                                name: "as".into(),
                                value: LayoutPropValue::Keyword("row-item".into()),
                            },
                        ],
                        vec![bare_text("row-item")],
                    ),
                ],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Ledger"))
            .unwrap()
            .output;
        assert!(out.contains("rows.forEach { rowItem ->"), "{out}");
        assert!(out.contains("Text(text = \"$rowItem\")"), "{out}");
        assert!(out.contains("Text(text = \"$displayName\")"), "{out}");
        assert!(!out.contains("Text(text = \"\")"), "{out}");
    }

    /// A bare-NAME `content:` becomes a Kotlin identifier, so a spelling that
    /// cannot be one is refused, the gate every other bare-NAME prop applies
    /// (`text_prop_expr`). The moslayout lexer cannot produce such a NAME
    /// today; this pins the defence if it ever loosens.
    #[test]
    fn text_bare_name_content_refuses_an_unsafe_identifier() {
        let m = component("Hostile", vec![], vec![]);
        let l = layout(
            "Hostile",
            node(
                "Column",
                vec![],
                vec![node(
                    "Text",
                    vec![LayoutProp {
                        name: "content".into(),
                        value: LayoutPropValue::Keyword("x\"); evil(\"".into()),
                    }],
                    vec![],
                )],
            ),
        );
        let err = from_pipeline(&m, &l, &empty_style("Hostile")).unwrap_err();
        assert!(
            matches!(err, PipelineEmitError::UnsafeSlotName(_)),
            "unexpected error: {err:?}"
        );
    }

    #[test]
    fn unsafe_component_name_is_rejected_up_front() {
        let m = component("X-y", vec![], vec![]); // dash not allowed in PascalCase id
        let l = layout("X-y", node("Box", vec![], vec![]));
        let err = from_pipeline(&m, &l, &empty_style("X-y")).unwrap_err();
        match err {
            PipelineEmitError::UnsafeSlotName(_) => {}
            other => panic!("expected UnsafeSlotName, got {other:?}"),
        }
    }

    #[test]
    fn unknown_primitive_returns_clear_error() {
        let m = component("X", vec![], vec![]);
        let l = layout("X", node("FloobertyFlobble", vec![], vec![]));
        let err = from_pipeline(&m, &l, &empty_style("X")).unwrap_err();
        let msg = format!("{err}");
        assert!(msg.contains("FloobertyFlobble"));
    }

    // ── For + If/Else + HostTable* lowering (UI34 PR-N) ──────────

    /// `For ( each: slot: rows, as: row, index: r )` lowers to a
    /// Kotlin `forEachIndexed` call.  The index binding is
    /// re-bound from `Int` to `Double` so verbatim Expr text like
    /// `( r == editRow )` compiles against `number`-typed slots.
    #[test]
    // Name mirrors the Kotlin `forEachIndexed` API it exercises.
    #[allow(non_snake_case)]
    fn for_with_index_emits_forEachIndexed_with_double_cast() {
        let for_node = node(
            "For",
            vec![
                LayoutProp {
                    name: "each".to_string(),
                    value: LayoutPropValue::SlotRef("rows".to_string()),
                },
                LayoutProp {
                    name: "as".to_string(),
                    value: LayoutPropValue::Keyword("row".to_string()),
                },
                LayoutProp {
                    name: "index".to_string(),
                    value: LayoutPropValue::Keyword("r".to_string()),
                },
            ],
            vec![node(
                "Text",
                vec![LayoutProp {
                    name: "content".to_string(),
                    value: LayoutPropValue::String("x".to_string()),
                }],
                vec![],
            )],
        );
        let l = layout("X", node("Column", vec![], vec![for_node]));
        let m = component("X", vec![], vec![]);
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            out.contains("rows.forEachIndexed { _kotlinIdxr, row ->"),
            "expected shadowed Int offset, got:\n{out}"
        );
        assert!(
            out.contains("val r: Double = _kotlinIdxr.toDouble()"),
            "expected Double re-bind, got:\n{out}"
        );
    }

    #[test]
    fn text_collection_access_uses_the_loops_int_index_shadow() {
        let for_node = node(
            "For",
            vec![
                LayoutProp {
                    name: "each".to_string(),
                    value: LayoutPropValue::SlotRef("headers".to_string()),
                },
                LayoutProp {
                    name: "as".to_string(),
                    value: LayoutPropValue::Keyword("header".to_string()),
                },
                LayoutProp {
                    name: "index".to_string(),
                    value: LayoutPropValue::Keyword("i".to_string()),
                },
            ],
            vec![node(
                "Text",
                vec![LayoutProp {
                    name: "content".to_string(),
                    value: LayoutPropValue::Expr("( bodies [ i ] )".to_string()),
                }],
                vec![],
            )],
        );
        let l = layout("Accordion", node("Column", vec![], vec![for_node]));
        let m = component(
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
        );
        let out = from_pipeline(&m, &l, &empty_style("Accordion"))
            .unwrap()
            .output;
        assert!(
            out.contains("Text(text = ( bodies [_kotlinIdxi] ))"),
            "collection access must use Kotlin's Int index shadow:\n{out}"
        );
        assert!(!out.contains("[ i ]"));
    }

    /// `For` without `index:` falls back to `.forEach { item -> ... }`
    /// — no rename needed because there's no shadowed parameter.
    #[test]
    // Name mirrors the Kotlin `forEach` API it exercises.
    #[allow(non_snake_case)]
    fn for_without_index_uses_simple_forEach() {
        let for_node = node(
            "For",
            vec![
                LayoutProp {
                    name: "each".to_string(),
                    value: LayoutPropValue::SlotRef("rows".to_string()),
                },
                LayoutProp {
                    name: "as".to_string(),
                    value: LayoutPropValue::Keyword("row".to_string()),
                },
            ],
            vec![],
        );
        let l = layout("X", node("Column", vec![], vec![for_node]));
        let m = component("X", vec![], vec![]);
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(out.contains("rows.forEach { row ->"), "got:\n{out}");
        assert!(
            !out.contains("_kotlinIdx"),
            "no rename without index:\n{out}"
        );
    }

    /// `If ( when: expr ) { … } Else { … }` lowers to a Kotlin
    /// `if (cond) { … } else { … }` block.
    #[test]
    fn if_else_lowers_to_kotlin_if_else() {
        let if_node = node(
            "If",
            vec![LayoutProp {
                name: "when".to_string(),
                value: LayoutPropValue::Expr("a == 1".to_string()),
            }],
            vec![node(
                "Text",
                vec![LayoutProp {
                    name: "content".to_string(),
                    value: LayoutPropValue::String("yes".to_string()),
                }],
                vec![],
            )],
        );
        let else_node = node(
            "Else",
            vec![],
            vec![node(
                "Text",
                vec![LayoutProp {
                    name: "content".to_string(),
                    value: LayoutPropValue::String("no".to_string()),
                }],
                vec![],
            )],
        );
        let l = layout("X", node("Column", vec![], vec![if_node, else_node]));
        let m = component("X", vec![], vec![]);
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(out.contains("if (_mosaicTruthy(a == 1)) {"));
        assert!(out.contains("} else {"));
        assert!(out.contains("\"yes\""));
        assert!(out.contains("\"no\""));
    }

    /// Each branch runs inside `_MosaicBranch { … }`, so its body is a
    /// lambda method of its own. A long view chain in a plain `if` piled
    /// every view into one JVM method, and Trestle's seventh view exceeded
    /// the 64 KB limit (`MethodTooLargeException`, C3a of #14018).
    #[test]
    fn each_if_branch_runs_in_its_own_composable_lambda() {
        let text = |content: &str| {
            node(
                "Text",
                vec![LayoutProp {
                    name: "content".to_string(),
                    value: LayoutPropValue::String(content.to_string()),
                }],
                vec![],
            )
        };
        let if_node = node(
            "If",
            vec![LayoutProp {
                name: "when".to_string(),
                value: LayoutPropValue::Expr("a == 1".to_string()),
            }],
            vec![text("yes")],
        );
        let else_node = node("Else", vec![], vec![text("no")]);
        let l = layout("X", node("Column", vec![], vec![if_node, else_node]));
        let m = component("X", vec![], vec![]);
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(out.contains(
            "@Composable\nprivate fun _MosaicBranch(content: @Composable () -> Unit) {\n    content()\n}"
        ));
        assert_eq!(out.matches("_MosaicBranch {").count(), 2, "one per branch");
        let then_at = out.find("if (_mosaicTruthy(a == 1)) {").unwrap();
        let yes_at = out.find("\"yes\"").unwrap();
        let wrap_at = out[then_at..].find("_MosaicBranch {").unwrap() + then_at;
        assert!(wrap_at < yes_at, "the then-branch body is inside the wrapper");
    }

    #[test]
    fn if_when_slot_ref_lowers_to_nullable_safe_kotlin_condition() {
        let if_node = node(
            "If",
            vec![LayoutProp {
                name: "when".to_string(),
                value: LayoutPropValue::SlotRef("visible".to_string()),
            }],
            vec![node(
                "Text",
                vec![LayoutProp {
                    name: "content".to_string(),
                    value: LayoutPropValue::String("shown".to_string()),
                }],
                vec![],
            )],
        );
        let l = layout("X", node("Column", vec![], vec![if_node]));
        let m = component("X", vec![slot("visible", SlotType::Bool, false)], vec![]);
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(out.contains("visible: Boolean?,"));
        assert!(out.contains("if (_mosaicTruthy(visible)) {"));
    }

    /// `when: true` literal folds at compile time — the else branch
    /// drops and only the then-children render.
    #[test]
    fn if_when_true_folds_to_then_branch_only() {
        let if_node = node(
            "If",
            vec![LayoutProp {
                name: "when".to_string(),
                value: LayoutPropValue::Keyword("true".to_string()),
            }],
            vec![node(
                "Text",
                vec![LayoutProp {
                    name: "content".to_string(),
                    value: LayoutPropValue::String("then".to_string()),
                }],
                vec![],
            )],
        );
        let else_node = node(
            "Else",
            vec![],
            vec![node(
                "Text",
                vec![LayoutProp {
                    name: "content".to_string(),
                    value: LayoutPropValue::String("never".to_string()),
                }],
                vec![],
            )],
        );
        let l = layout("X", node("Column", vec![], vec![if_node, else_node]));
        let m = component("X", vec![], vec![]);
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(out.contains("\"then\""));
        assert!(!out.contains("\"never\""));
        assert!(
            !out.contains("if ("),
            "literal fold must skip the marker:\n{out}"
        );
    }

    /// HostTable lowers to a vertical `Column` so head/body sub-tags
    /// stack in source order.  Sub-tags also lower to Column.
    #[test]
    fn host_table_and_sub_tags_lower_to_column() {
        let table = node(
            "HostTable",
            vec![],
            vec![
                node("HostTableHead", vec![], vec![]),
                node("HostTableBody", vec![], vec![]),
            ],
        );
        let l = layout("X", table);
        let m = component("X", vec![], vec![]);
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        // The root HostTable + both children all emit Column wrappers.
        assert!(
            out.matches("Column(modifier = Modifier.fillMaxWidth())")
                .count()
                >= 3,
            "expected at least 3 Column blocks (table + head + body), got:\n{out}"
        );
    }

    #[test]
    fn host_tooltip_uses_native_overlay_and_accessible_semantics() {
        let tooltip = node(
            "HostTooltip",
            vec![LayoutProp {
                name: "text".into(),
                value: LayoutPropValue::String("Save changes".into()),
            }],
            vec![node(
                "Text",
                vec![LayoutProp {
                    name: "content".into(),
                    value: LayoutPropValue::String("Save".into()),
                }],
                vec![],
            )],
        );
        let out = from_pipeline(
            &component("Toolbar", vec![], vec![]),
            &layout("Toolbar", tooltip),
            &empty_style("Toolbar"),
        )
        .unwrap()
        .output;

        assert!(out.contains("import androidx.compose.foundation.BasicTooltipBox"));
        assert!(out.contains("@OptIn(ExperimentalFoundationApi::class)"));
        assert!(out.contains("BasicTooltipBox("));
        assert!(out.contains("Surface(elevation = 4.dp)"));
        assert!(out.contains("Text(text = \"Save changes\", modifier = Modifier.padding(8.dp))"));
        assert!(out.contains(
            "Modifier.semantics(mergeDescendants = true) { contentDescription = \"Save changes\" }"
        ));
        assert!(out.contains("focusable = true,"));
        assert!(out.contains("Text(text = \"Save\")"));
    }

    #[test]
    fn host_tooltip_accepts_slot_and_loop_expression_text() {
        let slot_tooltip = node("HostTooltip", vec![slot_prop("text", "help-text")], vec![]);
        let slot_out = from_pipeline(
            &component(
                "Hint",
                vec![slot("help-text", SlotType::Text, true)],
                vec![],
            ),
            &layout("Hint", slot_tooltip),
            &empty_style("Hint"),
        )
        .unwrap()
        .output;
        assert!(slot_out.contains("Text(text = helpText, modifier = Modifier.padding(8.dp))"));
        assert!(slot_out.contains("contentDescription = helpText"));

        let loop_tooltip = node(
            "For",
            vec![
                slot_prop("each", "rows"),
                LayoutProp {
                    name: "as".into(),
                    value: LayoutPropValue::Keyword("row".into()),
                },
            ],
            vec![node(
                "HostTooltip",
                vec![expr_prop("text", "( row[1] )")],
                vec![node(
                    "Text",
                    vec![expr_prop("content", "( row[0] )")],
                    vec![],
                )],
            )],
        );
        let loop_out = from_pipeline(
            &component(
                "Timeline",
                vec![slot(
                    "rows",
                    SlotType::List(Box::new(ListInnerType::Text)),
                    true,
                )],
                vec![],
            ),
            &layout("Timeline", loop_tooltip),
            &empty_style("Timeline"),
        )
        .unwrap()
        .output;
        assert!(loop_out.contains("Text(text = ( row[1] ), modifier = Modifier.padding(8.dp))"));
        assert!(loop_out.contains("contentDescription = ( row[1] )"));
        assert!(loop_out.contains("Text(text = ( row[0] ))"));
    }

    // ── UI34 Compose part-style inlining (the spreadsheet fix) ─────────

    #[test]
    fn canonical_host_table_emits_native_collection_and_cell_semantics() {
        let (m, l, s) = visicalc_grid_triple();
        assert!(host_table_has_native_semantics(&l.root));

        let out = from_pipeline(&m, &l, &s).unwrap().output;
        for expected in [
            "import androidx.compose.ui.semantics.CollectionInfo",
            "collectionInfo = CollectionInfo(rowCount = viewportRows.size + 1, columnCount = columnHeaders.size)",
            "collectionItemInfo = CollectionItemInfo(rowIndex = 0, rowSpan = 1, columnIndex = _kotlinIdxch, columnSpan = 1); heading()",
            "collectionItemInfo = CollectionItemInfo(rowIndex = _kotlinIdxr + 1, rowSpan = 1, columnIndex = _kotlinIdxc, columnSpan = 1)",
        ] {
            assert!(out.contains(expected), "missing {expected:?}:\n{out}");
        }

        let mut unsupported = l.root.clone();
        unsupported
            .children
            .push(node("HostTableFoot", vec![], vec![]));
        assert!(!host_table_has_native_semantics(&unsupported));
        assert!(!host_table_has_native_semantics(&node(
            "HostTable",
            vec![],
            vec![]
        )));
    }

    /// Body cell `Box [cell]` threads the column width from the
    /// enclosing cell `For`'s Int index shadow (`_kotlinIdxc`), NOT the
    /// `Double`-rebound `c` (which can't index a Kotlin `List`).
    #[test]
    fn body_cell_threads_column_width_via_int_index_shadow() {
        let (m, l, s) = visicalc_grid_triple();
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        assert!(
            out.contains(".width(columnWidths[_kotlinIdxc].dp)"),
            "expected Int-shadow width index, got:\n{out}"
        );
        // Header cells thread the header For's index shadow.
        assert!(
            out.contains(".width(columnWidths[_kotlinIdxch].dp)"),
            "expected header width index, got:\n{out}"
        );
    }

    /// Body cell emits the full Modifier chain: border, padding, height.
    #[test]
    fn body_cell_emits_border_padding_height() {
        let (m, l, s) = visicalc_grid_triple();
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        assert!(
            out.contains(".border(1.dp, Color(0xFF3F3F46))"),
            "border:\n{out}"
        );
        assert!(out.contains(".padding(2.dp)"), "padding:\n{out}");
        assert!(out.contains(".height(22.dp)"), "height:\n{out}");
    }

    /// The two `state-when-*` predicates fold into ONE nested `if/else`
    /// background expression — editing (last layer) is the OUTERMOST
    /// condition, then selected, then the Transparent base.
    #[test]
    fn body_cell_state_when_folds_into_if_else_background() {
        let (m, l, s) = visicalc_grid_triple();
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        assert!(
            out.contains(
                ".background(if (_mosaicTruthy(( r == editRow && c == editCol ))) Color(0xFF1F4F3F) \
                 else if (_mosaicTruthy(( r == selectedRow && c == selectedCol ))) Color(0xFF264F78) \
                 else Color.Transparent)"
            ),
            "expected folded state background, got:\n{out}"
        );
    }

    // ===================================================================
    // text-align per composable -- #14839.
    //
    // These test `container_alignment_arguments` directly rather than
    // through a whole emit. The unit under test is a mapping from
    // (composable, align, gap) to named arguments, and the thing that was
    // wrong was the MAPPING, not the plumbing -- a full-emit assertion
    // would have passed just as happily on `Row(contentAlignment = ..)`,
    // which is what shipped.
    //
    // Every expectation here was checked against `gradle compileKotlin` on a
    // generated project before being written down. `contentAlignment` on a
    // Row analysed fine to the eye and only kotlinc rejected it.
    // ===================================================================

    /// UI73 — a table wired for virtual scrolling routes its wheel; one
    /// that is not gets no handler at all.
    ///
    /// Asserted as a PAIR: the negative alone would pass on a predicate
    /// that never fires, and the positive alone would pass on one that
    /// always does.
    #[test]
    fn table_wheel_routing_is_emitted_only_when_the_table_is_wired_for_it() {
        fn table(with_window: bool) -> LayoutNode {
            let mut props = vec![LayoutProp {
                name: "onViewportShift".into(),
                value: LayoutPropValue::EmitRef("onViewportShift".into()),
            }];
            if with_window {
                props.push(LayoutProp {
                    name: "viewport-offset".into(),
                    value: LayoutPropValue::SlotRef("viewport-offset".into()),
                });
                props.push(LayoutProp {
                    name: "total-rows".into(),
                    value: LayoutPropValue::SlotRef("total-rows".into()),
                });
            }
            LayoutNode {
                tag: "HostTable".into(),
                part_name: None,
                props,
                children: vec![],
            }
        }
        // Wired but with no recognisable body-row collection: still no
        // handler, because the clamp has nothing to measure against.
        assert!(
            !host_table_has_wheel_routing(&table(true)),
            "a table with no body rows has no rendered count to clamp to"
        );
        // Missing the window slots: no handler either.
        assert!(
            !host_table_has_wheel_routing(&table(false)),
            "a shift event without offset and total cannot be clamped"
        );
    }

    /// A Box has no wrapping equivalent, so `flex-wrap` is still reported
    /// there -- while a Row that wraps is not. Both directions, because a
    /// filter that never fires would pass the positive alone.
    #[test]
    fn flex_wrap_is_reported_only_where_it_cannot_reach_a_composable() {
        let style = |part: &str| StyleDef {
            component_name: "S".into(),
            parts: vec![PartStyle {
                name: part.into(),
                base: vec![sprop("flex-wrap", "wrap")],
                transitions: vec![],
                states: vec![],
            }],
        };
        let mut wrapping = node("Row", vec![], vec![]);
        wrapping.part_name = Some("r".into());
        let drops = dropped_style_properties_in_layout(&style("r"), Some(&wrapping));
        assert!(
            !drops.iter().any(|d| d.name == "flex-wrap"),
            "a Row that wraps must not be reported as dropping it: {drops:?}"
        );

        let mut stacked = node("Stack", vec![], vec![]);
        stacked.part_name = Some("r".into());
        let drops = dropped_style_properties_in_layout(&style("r"), Some(&stacked));
        assert!(
            drops.iter().any(|d| d.name == "flex-wrap"),
            "a Box cannot wrap; the drop must still be reported: {drops:?}"
        );
    }

    /// A file needing BOTH opt-ins gets ONE annotation.
    ///
    /// `@file:OptIn` is not repeatable, so emitting a second one is a Kotlin
    /// compile error. Trestle is the product that hits it -- drag-and-drop
    /// plus the calendar's wrapping row -- and it reached CI because I
    /// rendered Engram (which compiles) but only GENERATED Trestle.
    #[test]
    fn both_opt_ins_merge_into_one_annotation() {
        let m = component("Both", vec![], vec![]);
        let style = StyleDef {
            component_name: "Both".into(),
            parts: vec![PartStyle {
                name: "bar".into(),
                base: vec![sprop("flex-wrap", "wrap")],
                transitions: vec![],
                states: vec![],
            }],
        };
        let mut row = node("Row", vec![], vec![node("HostDraggable", vec![], vec![])]);
        row.part_name = Some("bar".into());
        let out = from_pipeline(&m, &layout("Both", row), &style)
            .expect("emit")
            .output;
        assert_eq!(
            out.matches("@file:OptIn(").count(),
            1,
            "two @file:OptIn annotations do not compile:\n{out}"
        );
        assert!(out.contains("ExperimentalComposeUiApi::class"), "got:\n{out}");
        assert!(out.contains("ExperimentalLayoutApi::class"), "got:\n{out}");
    }

    /// #14836 — `flex-wrap: wrap` picks a wrapping composable, because
    /// Compose's `Row` does not wrap at any width.
    ///
    /// The fixture uses a ROOT Row deliberately: the first attempt patched
    /// the two functions that CHOOSE a composable and missed the two that
    /// WRITE one, and a root Row goes through `emit_container` rather than
    /// `emit_container_frame`. A nested-only fixture would have passed.
    #[test]
    fn flex_wrap_upgrades_a_root_row_to_flowrow() {
        let m = component("Wrapper", vec![], vec![]);
        let style = StyleDef {
            component_name: "Wrapper".into(),
            parts: vec![PartStyle {
                name: "bar".into(),
                base: vec![sprop("flex-wrap", "wrap")],
                transitions: vec![],
                states: vec![],
            }],
        };
        let mut row = node("Row", vec![], vec![node("Text", vec![], vec![])]);
        row.part_name = Some("bar".into());
        let out = from_pipeline(&m, &layout("Wrapper", row), &style)
            .expect("emit")
            .output;
        assert!(out.contains("FlowRow("), "expected FlowRow:\n{out}");
        assert!(
            out.contains("@file:OptIn(androidx.compose.foundation.layout.ExperimentalLayoutApi::class)"),
            "FlowRow needs its opt-in:\n{out}"
        );
        assert!(out.contains("import androidx.compose.foundation.layout.FlowRow"));
    }

    /// The same property on a NESTED Row, which takes the other writer.
    #[test]
    fn flex_wrap_upgrades_a_nested_row_to_flowrow() {
        let m = component("Wrapper", vec![], vec![]);
        let style = StyleDef {
            component_name: "Wrapper".into(),
            parts: vec![PartStyle {
                name: "bar".into(),
                base: vec![sprop("flex-wrap", "wrap")],
                transitions: vec![],
                states: vec![],
            }],
        };
        let mut row = node("Row", vec![], vec![node("Text", vec![], vec![])]);
        row.part_name = Some("bar".into());
        let root = node("Column", vec![], vec![row]);
        let out = from_pipeline(&m, &layout("Wrapper", root), &style)
            .expect("emit")
            .output;
        assert!(out.contains("FlowRow("), "expected FlowRow:\n{out}");
    }

    /// Without the property nothing changes, and the experimental opt-in
    /// must NOT appear -- it would be a gratuitous header change on every
    /// project that does not wrap.
    #[test]
    fn without_flex_wrap_the_row_and_header_are_untouched() {
        let m = component("Plain", vec![], vec![]);
        let l = layout("Plain", node("Row", vec![], vec![node("Text", vec![], vec![])]));
        let out = from_pipeline(&m, &l, &empty_style("Plain"))
            .expect("emit")
            .output;
        assert!(!out.contains("FlowRow("), "got:\n{out}");
        assert!(!out.contains("ExperimentalLayoutApi"), "got:\n{out}");
    }

    /// #14834 — `justify-content` reaches the arrangement slot.
    #[test]
    fn justify_content_lowers_to_the_main_axis_arrangement() {
        assert_eq!(
            container_arrangement_arguments("Row", None, None, Some("space-between"), None),
            vec!["horizontalArrangement = Arrangement.SpaceBetween"]
        );
        // On a Column the same property drives the VERTICAL arrangement.
        assert_eq!(
            container_arrangement_arguments("Column", None, None, Some("space-between"), None),
            vec!["verticalArrangement = Arrangement.SpaceBetween"]
        );
    }

    /// #14834 — `align-items` reaches the cross-axis alignment, which is a
    /// different slot per composable.
    #[test]
    fn align_items_lowers_to_the_cross_axis_alignment() {
        // On a Row the cross axis is VERTICAL -- the mistake the first
        // implementation made was sending this to the main axis.
        assert_eq!(
            container_arrangement_arguments("Row", None, None, None, Some("center")),
            vec!["verticalAlignment = Alignment.CenterVertically"]
        );
        // On a Column it is horizontal.
        assert_eq!(
            container_arrangement_arguments("Column", None, None, None, Some("center")),
            vec!["horizontalAlignment = Alignment.CenterHorizontally"]
        );
    }

    /// Collision (a): a DISTRIBUTING `justify-content` displaces `gap`,
    /// because `Arrangement.spacedBy` takes an Alignment and SpaceBetween is
    /// an Arrangement -- they cannot compose.
    #[test]
    fn distributing_justify_content_displaces_gap() {
        assert_eq!(
            container_arrangement_arguments("Row", None, Some("12"), Some("space-between"), None),
            vec!["horizontalArrangement = Arrangement.SpaceBetween"]
        );
    }

    /// ...but a NON-distributing one keeps the gap, folded in through
    /// `spacedBy`, so nothing is lost in the common case.
    #[test]
    fn non_distributing_justify_content_keeps_the_gap() {
        assert_eq!(
            container_arrangement_arguments("Row", None, Some("12"), Some("center"), None),
            vec!["horizontalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterHorizontally)"]
        );
    }

    /// Collision (b): on a Column both `align` (from `text-align`) and
    /// `align-items` want `horizontalAlignment`. The explicit cross-axis
    /// property wins over the borrowed text one.
    #[test]
    fn align_items_beats_text_align_on_a_column() {
        let args = container_arrangement_arguments("Column", Some("end"), None, None, Some("center"));
        assert_eq!(args, vec!["horizontalAlignment = Alignment.CenterHorizontally"]);
    }

    #[test]
    fn box_keeps_content_alignment() {
        assert_eq!(
            container_arrangement_arguments("Box", Some("center"), None, None, None),
            vec!["contentAlignment = Alignment.Center"]
        );
        assert_eq!(
            container_arrangement_arguments("Box", Some("start"), None, None, None),
            vec!["contentAlignment = Alignment.CenterStart"]
        );
        assert_eq!(
            container_arrangement_arguments("Box", Some("end"), None, None, None),
            vec!["contentAlignment = Alignment.CenterEnd"]
        );
    }

    #[test]
    fn a_box_drops_gap_rather_than_arranging_it() {
        // A Box stacks its children, so a gap is meaningless there rather
        // than unsupported -- and `Arrangement` is not a Box argument at all.
        assert!(container_arrangement_arguments("Box", None, Some("12"), None, None).is_empty());
    }

    #[test]
    fn row_text_align_is_an_arrangement_not_content_alignment() {
        // The #14839 regression in one line: `contentAlignment` is Box-only,
        // and `Row(contentAlignment = ..)` does not compile.
        let args = container_arrangement_arguments("Row", Some("center"), None, None, None);
        assert_eq!(args, vec!["horizontalArrangement = Arrangement.Center"]);
        assert!(
            !args.iter().any(|a| a.contains("contentAlignment")),
            "got: {args:?}"
        );
    }

    #[test]
    fn row_folds_gap_and_text_align_into_one_argument() {
        // Both want `horizontalArrangement`. Emitting it twice is a duplicate
        // named argument and also does not compile, so the two-argument
        // `spacedBy` form is the resolution rather than a precedence rule.
        let args = container_arrangement_arguments("Row", Some("center"), Some("12"), None, None);
        assert_eq!(
            args,
            vec!["horizontalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterHorizontally)"]
        );
        assert_eq!(args.len(), 1, "one argument, not two: {args:?}");
    }

    #[test]
    fn column_alignment_and_gap_are_different_axes() {
        // Unlike a Row these do not collide, so both are emitted.
        assert_eq!(
            container_arrangement_arguments("Column", Some("center"), Some("8"), None, None),
            vec![
                "horizontalAlignment = Alignment.CenterHorizontally",
                "verticalArrangement = Arrangement.spacedBy(8.dp)",
            ]
        );
    }

    #[test]
    fn no_alignment_and_no_gap_emits_nothing() {
        for composable in ["Box", "Row", "Column"] {
            assert!(
                container_arrangement_arguments(composable, None, None, None, None).is_empty(),
                "{composable} invented an argument"
            );
        }
    }

    /// Body cell is a flow container with `horizontalAlignment =
    /// Alignment.End` (from `text-align: right`).
    ///
    /// Was `Box(contentAlignment = Alignment.CenterEnd)` until UI60 (#14828)
    /// made `Box` lower to `Column`. Same authored intent -- the cell's
    /// content is right-aligned -- expressed with the argument a Column
    /// actually has.
    #[test]
    fn body_cell_uses_content_alignment_center_end() {
        let (m, l, s) = visicalc_grid_triple();
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        assert!(
            out.contains("horizontalAlignment = Alignment.End,"),
            "expected CenterEnd alignment, got:\n{out}"
        );
    }

    /// Header cell carries the `#2d2d30` background + `Alignment.Center`,
    /// and its Text wears the `header-cell` color `#9d9d9d`.
    #[test]
    fn header_cell_background_alignment_and_text_color() {
        let (m, l, s) = visicalc_grid_triple();
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        assert!(
            out.contains(".background(Color(0xFF2D2D30))"),
            "header bg:\n{out}"
        );
        assert!(
            out.contains("horizontalAlignment = Alignment.CenterHorizontally,"),
            "header align:\n{out}"
        );
        assert!(
            out.contains("color = Color(0xFF9D9D9D)"),
            "expected header text color, got:\n{out}"
        );
    }

    /// The `cell` part declares NO base color — only `state selected {
    /// color: #ffffff }`.  The not-selected arm must fall back to the
    /// `sheet`-inherited `#cccccc`, NOT `Color.Unspecified`, and the
    /// inherited monospace / 12sp font flows down too.
    #[test]
    fn body_cell_text_inherits_sheet_color_and_font() {
        let (m, l, s) = visicalc_grid_triple();
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        assert!(
            out.contains(
                "color = if (_mosaicTruthy(( r == selectedRow && c == selectedCol ))) \
                 Color(0xFFFFFFFF) else Color(0xFFCCCCCC)"
            ),
            "expected selected→white / base→inherited-#cccccc, got:\n{out}"
        );
        assert!(
            out.contains("fontFamily = FontFamily.Monospace, fontSize = 12.sp"),
            "expected inherited monospace/size on cell text, got:\n{out}"
        );
    }

    /// Regression: a styled cell container must NEVER fall back to the
    /// styleless `Modifier.fillMaxWidth()` one-liner, and a styleless
    /// component must NEVER gain a spurious styled chain.
    ///
    /// The composable is `Column` rather than `Box` since UI60 (#14828); the
    /// claim is about the STYLE CHAIN and is unaffected by which container
    /// carries it.
    #[test]
    fn styled_grid_never_emits_fillmaxwidth_box_but_styleless_passes_through() {
        let (m, l, s) = visicalc_grid_triple();
        let styled = from_pipeline(&m, &l, &s).unwrap().output;
        // The CELL container specifically, anchored on the loop that produces
        // cells. Before UI60 this could assert `!contains("Box(modifier =
        // Modifier.fillMaxWidth())")` over the whole file, because every Box
        // in the grid WAS a cell. Now cells are Columns, and so are the
        // colgroup/thead/tbody wrappers, which have always been legitimately
        // unstyled one-liners -- the file-wide string no longer names the
        // population it is trying to measure.
        let cell_opener = styled
            .split("row.forEachIndexed { _kotlinIdxc, v ->")
            .nth(1)
            .expect("styled grid emits a cell loop");
        assert!(
            !cell_opener.starts_with("\n                    val c: Double = _kotlinIdxc.toDouble()\n                    Column(modifier = Modifier.fillMaxWidth())"),
            "styled cell fell back to the unstyled one-liner, got:\n{styled}"
        );
        assert!(
            cell_opener.contains(".background(") && cell_opener.contains(".padding("),
            "styled cell lost its style chain, got:\n{styled}"
        );

        // A styleless pipeline (empty .msl) is byte-identical to the
        // v0.1.0 passthrough — labelled Text, fillMaxWidth Box, no Color.
        let plain_m = component("X", vec![], vec![]);
        let plain_l = layout(
            "X",
            node(
                "Box",
                vec![],
                vec![node("Text", vec![expr_prop("content", "( v )")], vec![])],
            ),
        );
        let plain = from_pipeline(&plain_m, &plain_l, &empty_style("X"))
            .unwrap()
            .output;
        assert!(
            plain.contains("Column(modifier = Modifier.fillMaxWidth()) {"),
            "styleless Box should keep fillMaxWidth, got:\n{plain}"
        );
        assert!(
            plain.contains("Text(text = ( v ))") && !plain.contains("color ="),
            "styleless Text should stay labelled with no color, got:\n{plain}"
        );
    }

    // ========================================================================
    // UI39 — `Path` drawing primitive (#12028 item 3)
    // ========================================================================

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

    #[test]
    fn path_circle_lowers_to_box_with_circle_shape() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node(
                "Stack",
                vec![],
                vec![path_node(
                    "moon-disc",
                    "circle",
                    &[("cx", 17.0), ("cy", 17.0), ("r", 17.0)],
                )],
            ),
        );
        let s = style_def(
            "X",
            vec![part(
                "moon-disc",
                vec![
                    sprop("background", "#b3a99c"),
                    sprop("border-color", "#1a1714"),
                    sprop("border-width", "2px"),
                ],
                vec![],
            )],
        );
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        assert!(
            out.contains(".offset(x = 0.dp, y = 0.dp)"),
            "got:\n{out}"
        );
        assert!(out.contains(".size(34.dp)"), "got:\n{out}");
        assert!(
            out.contains(".background(Color(0xFFB3A99C), CircleShape)"),
            "got:\n{out}"
        );
        assert!(
            out.contains(".border(2.dp, Color(0xFF1A1714), CircleShape)"),
            "got:\n{out}"
        );
        assert!(out.contains("import androidx.compose.foundation.shape.CircleShape"));
        assert!(!out.contains("import androidx.compose.foundation.Canvas"));
    }

    #[test]
    fn path_circle_offset_center_computes_position_from_radius() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node(
                "Stack",
                vec![],
                vec![path_node(
                    "moon-bite",
                    "circle",
                    &[("cx", 22.0), ("cy", 12.0), ("r", 17.0)],
                )],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            out.contains(".offset(x = 5.dp, y = -5.dp)"),
            "offset must be cx-r/cy-r, got:\n{out}"
        );
    }

    #[test]
    fn path_line_lowers_to_canvas_with_graphics_path() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node(
                "Stack",
                vec![],
                vec![path_node(
                    "tick",
                    "line",
                    &[("x1", 4.0), ("y1", 4.0), ("x2", 12.0), ("y2", 12.0)],
                )],
            ),
        );
        let s = style_def(
            "X",
            vec![part(
                "tick",
                vec![
                    sprop("border-color", "#ffffff"),
                    sprop("border-width", "2px"),
                ],
                vec![],
            )],
        );
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        assert!(
            out.contains("Canvas(modifier = Modifier.size(12.dp, 12.dp)) {"),
            "got:\n{out}"
        );
        assert!(out.contains("moveTo(4f, 4f)"), "got:\n{out}");
        assert!(out.contains("lineTo(12f, 12f)"), "got:\n{out}");
        assert!(
            out.contains("drawPath(path = path, color = Color(0xFFFFFFFF), style = Stroke(width = 2f))"),
            "got:\n{out}"
        );
        assert!(out.contains("import androidx.compose.foundation.Canvas"));
        assert!(out.contains("import androidx.compose.ui.graphics.Path"));
        assert!(out.contains("import androidx.compose.ui.graphics.drawscope.Stroke"));
    }

    #[test]
    fn path_curve_lowers_to_canvas_with_quadratic_bezier() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node(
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
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(out.contains("moveTo(0f, 0f)"), "got:\n{out}");
        assert!(
            out.contains("quadraticBezierTo(10f, -5f, 20f, 0f)"),
            "got:\n{out}"
        );
        assert!(!out.contains("drawPath(path = path, color = Color"));
    }

    #[test]
    fn path_helpers_import_only_fires_for_canvas_kinds() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node(
                "Stack",
                vec![],
                vec![path_node(
                    "dot",
                    "circle",
                    &[("cx", 4.0), ("cy", 4.0), ("r", 4.0)],
                )],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            !out.contains("import androidx.compose.foundation.Canvas"),
            "a circle-only tree must not pay for the Canvas import, got:\n{out}"
        );

        let m2 = component("Y", vec![], vec![]);
        let l2 = layout("Y", node("Box", vec![], vec![]));
        let out2 = from_pipeline(&m2, &l2, &empty_style("Y")).unwrap().output;
        assert!(
            !out2.contains("CircleShape") && !out2.contains("Canvas"),
            "a layout with no Path must not pay for either import, got:\n{out2}"
        );
    }

    #[test]
    fn path_missing_kind_is_a_clear_error() {
        let m = component("X", vec![], vec![]);
        let l = layout("X", node("Path", vec![], vec![]));
        let err = from_pipeline(&m, &l, &empty_style("X")).unwrap_err();
        assert!(matches!(err, PipelineEmitError::UnknownPrimitive(msg) if msg.contains("kind")));
    }

    #[test]
    fn path_missing_coordinate_is_a_clear_error_not_a_default() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node(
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
    fn path_slot_bound_circle_centre_becomes_a_float_expression() {
        // #16926: a bound centre was a compile error, so no data-driven
        // circle could render. The authored `cx - r` is now Kotlin source,
        // with the literal radius written as a Float so the subtraction
        // type-checks.
        let m = component("X", vec![], vec![]);
        let mut circle = path_node("dot", "circle", &[("cy", 5.0), ("r", 5.0)]);
        circle.props.push(LayoutProp {
            name: "cx".to_string(),
            value: LayoutPropValue::SlotRef("dot-x".to_string()),
        });
        let out = from_pipeline(&m, &layout("X", circle), &empty_style("X"))
            .expect("ok")
            .output;
        assert!(
            out.contains(".offset(x = ((dotX).toFloat().let { if (it.isFinite()) it else 0f } - 5f).dp, y = (5f - 5f).dp)"),
            "{out}"
        );
        assert!(out.contains(".size(10.dp)"), "a literal radius keeps a literal size: {out}");
    }

    #[test]
    fn path_line_binds_for_item_coordinates_as_floats() {
        // SpiceWorkbench's waveform shape: each segment is a list element.
        let m = component("X", vec![], vec![]);
        let mut line = path_node("segment", "line", &[("y2", 188.0)]);
        for (name, expr) in [("x1", "segment[0]"), ("y1", "segment[1]"), ("x2", "segment[2]")] {
            line.props.push(LayoutProp {
                name: name.to_string(),
                value: LayoutPropValue::Expr(expr.to_string()),
            });
        }
        let out = from_pipeline(&m, &layout("X", line), &empty_style("X"))
            .expect("ok")
            .output;
        assert!(
            out.contains("moveTo((segment[0]).toFloat().let { if (it.isFinite()) it else 0f }, (segment[1]).toFloat().let { if (it.isFinite()) it else 0f })"),
            "{out}"
        );
        assert!(out.contains("lineTo((segment[2]).toFloat().let { if (it.isFinite()) it else 0f }, 188f)"), "{out}");
        assert!(
            out.contains(
                "Canvas(modifier = Modifier.size(maxOf(0f, (segment[0]).toFloat().let { if (it.isFinite()) it else 0f }, (segment[2]).toFloat().let { if (it.isFinite()) it else 0f }).dp, maxOf(0f, (segment[1]).toFloat().let { if (it.isFinite()) it else 0f }, 188f).dp))"
            ),
            "{out}"
        );
    }

    #[test]
    fn path_bound_radius_is_floored_at_zero() {
        // A negative size is not a shape; a diverged value must not reach
        // `.size`.
        let m = component("X", vec![], vec![]);
        let mut circle = path_node("dot", "circle", &[("cx", 10.0), ("cy", 10.0)]);
        circle.props.push(LayoutProp {
            name: "r".to_string(),
            value: LayoutPropValue::Expr("size".to_string()),
        });
        let out = from_pipeline(&m, &layout("X", circle), &empty_style("X"))
            .expect("ok")
            .output;
        let r = "((size).toFloat().let { if (it.isFinite()) it else 0f }).coerceAtLeast(0f)";
        assert!(out.contains(&format!(".size((2f * {r}).dp)")), "{out}");
    }

    #[test]
    fn path_bound_coordinate_with_an_unsafe_slot_name_is_refused() {
        let m = component("X", vec![], vec![]);
        let mut circle = path_node("dot", "circle", &[("cy", 1.0), ("r", 1.0)]);
        circle.props.push(LayoutProp {
            name: "cx".to_string(),
            value: LayoutPropValue::SlotRef("x); evil(".to_string()),
        });
        let err = from_pipeline(&m, &layout("X", circle), &empty_style("X")).unwrap_err();
        assert!(matches!(err, PipelineEmitError::UnsafeSlotName(_)), "{err:?}");
    }

    #[test]
    fn path_arc_kind_is_a_named_stretch_goal_not_a_generic_error() {
        let m = component("X", vec![], vec![]);
        let l = layout(
            "X",
            node(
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

    // ── The JVM's 255-argument limit ────────────────────────────────────────

    fn text_slot(name: &str) -> SlotDecl {
        SlotDecl {
            name: name.to_string(),
            r#type: SlotType::Text,
            required: true,
            default: None,
        }
    }

    fn number_slot(name: &str, required: bool) -> SlotDecl {
        SlotDecl {
            name: name.to_string(),
            r#type: SlotType::Number,
            required,
            default: None,
        }
    }

    #[test]
    fn slot_cost_matches_the_measured_jvm_boundary() {
        // Measured, not assumed. A probe that compiled AND LOADED composables
        // of increasing arity put the boundary at exactly 229 String slots:
        //
        //   N=229 -> 254 slots -> loads
        //   N=230 -> 256 slots -> ClassFormatError
        //
        // `compileKotlin` succeeds for both, so a compile-only probe would have
        // reported no boundary at all.
        let at: Vec<SlotDecl> = (0..229).map(|i| text_slot(&format!("s{i}"))).collect();
        let over: Vec<SlotDecl> = (0..230).map(|i| text_slot(&format!("s{i}"))).collect();

        assert_eq!(compose_signature_slot_cost(&at), 254);
        assert_eq!(compose_signature_slot_cost(&over), 256);
        assert!(!needs_props_object(&at), "229 slots fit and must stay positional");
        assert!(needs_props_object(&over), "230 slots do not fit");
    }

    #[test]
    fn a_non_null_double_costs_two_slots_and_a_nullable_one_costs_one() {
        // `Double` is a JVM primitive taking two slots; `Double?` boxes to
        // java.lang.Double, a reference taking one. So the same declared type
        // costs different amounts depending on whether the slot is optional --
        // easy to miss, and it lowers the real ceiling for numeric components.
        let required = vec![number_slot("a", true)];
        let optional = vec![number_slot("a", false)];
        assert_eq!(compose_signature_slot_cost(&required), 5); // 2 + dispatch + composer + 1 mask
        assert_eq!(compose_signature_slot_cost(&optional), 4); // 1 + dispatch + composer + 1 mask
    }

    #[test]
    fn small_components_keep_positional_parameters() {
        // Compose skips recomposition PER PARAMETER. Collapsing every component
        // into one object would trade a load-time crash for a performance
        // regression across the board, so the props shape is used only where
        // the signature genuinely does not fit.
        let slots: Vec<SlotDecl> = (0..10).map(|i| text_slot(&format!("s{i}"))).collect();
        assert!(!needs_props_object(&slots));
    }

    #[test]
    fn the_props_object_is_grouped_because_a_constructor_is_a_signature_too() {
        // The first version of this fix emitted ONE data class holding every
        // slot. That moved the failure rather than removing it: a 254-property
        // data class overflows its own constructor and its generated copy().
        // The emitted class is therefore chunked, and this pins that.
        let slots: Vec<SlotDecl> = (0..254).map(|i| text_slot(&format!("s{i}"))).collect();
        let mut out = String::new();
        emit_props_data_class(&mut out, "Big", &slots).expect("props classes");

        let groups = 254usize.div_ceil(PROPS_GROUP_SIZE);
        for index in 0..groups {
            assert!(
                out.contains(&format!("data class BigProps{index}(")),
                "expected group {index}"
            );
        }
        assert!(out.contains("data class BigProps("));
        assert!(
            out.matches("@Immutable").count() > groups,
            "every props class needs @Immutable, or Compose treats it as \
             unstable and recomposes the whole component on any change"
        );

        // No emitted class may declare more properties than a constructor can take.
        for block in out.split("data class ").skip(1) {
            let properties = block.matches("    val ").count();
            assert!(
                properties <= PROPS_GROUP_SIZE,
                "a props class declared {properties} properties, over the group size"
            );
        }
    }

    #[test]
    fn destructuring_reads_through_the_group_that_holds_each_slot() {
        // The body refers to slots by bare name, so the preamble binds locals.
        // Locals are not argument slots, which is what keeps this a change to
        // the signature only -- and the group index has to match where the
        // field actually lives, or the generated Kotlin will not compile.
        let slots: Vec<SlotDecl> = (0..PROPS_GROUP_SIZE + 2)
            .map(|i| text_slot(&format!("s{i}")))
            .collect();
        let mut out = String::new();
        emit_props_destructuring(&mut out, &slots).expect("destructuring");

        assert!(out.contains("val s0 = props.group0.s0"));
        assert!(
            out.contains(&format!("val s{n} = props.group1.s{n}", n = PROPS_GROUP_SIZE)),
            "the first slot past the group size must read from group1"
        );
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

        assert!(out.contains("_mosaicTruthy(disabled)"), "got:\n{out}");
        // r#"disabled == "disabled""# is what the enum shape would emit for a bool slot. It is
        // always false, which is the silent no-op UI57 fixes (#14639).
        assert!(!out.contains(r#"disabled == "disabled""#), "got:\n{out}");
        // The enum axis in the same component must be untouched.
        assert!(out.contains(r#"variant == "danger""#), "got:\n{out}");
    }


    // ---- HostScroll (#14732) -----------------------------------------

    /// UI79 — a non-solid border is DRAWN; `Modifier.border` has no dash.
    ///
    /// Both directions: `solid` (and an unauthored style) must keep the
    /// byte-identical `Modifier.border`, because switching every bordered
    /// part to a hand-drawn stroke would look like success here while
    /// changing output everywhere.
    #[test]
    fn ui79_a_dashed_border_is_drawn_not_bordered() {
        let render = |style_value: Option<&str>| {
            let mut base = vec![
                sprop("border-width", "2px"),
                sprop("border-color", "#243146"),
                sprop("border-radius", "8px"),
            ];
            if let Some(v) = style_value {
                base.push(sprop("border-style", v));
            }
            let style = StyleDef {
                component_name: "S".to_string(),
                parts: vec![PartStyle {
                    name: "boxy".to_string(),
                    base,
                    transitions: vec![],
                    states: vec![],
                }],
            };
            let mut root = node("Column", vec![], vec![]);
            root.part_name = Some("boxy".to_string());
            from_pipeline(&component("S", vec![], vec![]), &layout("S", root), &style)
                .unwrap()
                .output
        };

        // The control: no style, and an explicit `solid`, both keep
        // `Modifier.border` and draw nothing by hand.
        for control in [None, Some("solid")] {
            let out = render(control);
            assert!(out.contains(".border(2.dp,"), "control {control:?} — got:\n{out}");
            assert!(
                !out.contains("dashPathEffect"),
                "control {control:?} must not draw — got:\n{out}"
            );
        }

        let dashed = render(Some("\"dashed\""));
        assert!(
            dashed.contains("dashPathEffect(floatArrayOf(4.dp.toPx(), 4.dp.toPx())"),
            "got:\n{dashed}"
        );
        // `drawWithContent`, not `drawBehind`: this sits after
        // `.background(..)` in the chain, and drawing behind there paints
        // the dashes UNDER the background. Measured — the Kotlin compiled,
        // the stroke ran, and nothing appeared.
        assert!(dashed.contains(".drawWithContent {"), "got:\n{dashed}");
        // The authored corner radius must survive; a plain `drawRect`
        // would square off every rounded box that dashes.
        assert!(
            dashed.contains("cornerRadius = CornerRadius(8.dp.toPx())"),
            "got:\n{dashed}"
        );
        assert!(
            !dashed.contains(".border(2.dp,"),
            "a dashed border must REPLACE the solid one — got:\n{dashed}"
        );

        // `dotted` is a round cap with a zero-length on-segment; a short
        // dash is not a dot.
        let dotted = render(Some("\"dotted\""));
        assert!(dotted.contains("cap = StrokeCap.Round"), "got:\n{dotted}");
        assert!(dotted.contains("floatArrayOf(0f,"), "got:\n{dotted}");
    }

    /// UI59 §4 — an UNANNOTATED Row child is not starved.
    ///
    /// This is the general rule, and it needed no authored opt-in: CSS
    /// gives every flex item `min-width: auto`, and Compose has no such
    /// floor. §8 rejected three mechanisms because each merely chose a
    /// different child to starve; all three were `weight`-based, and this
    /// one is not.
    #[test]
    fn ui59_an_unannotated_row_child_keeps_its_width() {
        let render = |props: Vec<StyleProp>, parent: &str| {
            let mut child = node("Column", vec![], vec![]);
            child.part_name = Some("chip".to_string());
            let style = StyleDef {
                component_name: "S".to_string(),
                parts: vec![PartStyle {
                    name: "chip".to_string(),
                    base: props,
                    transitions: vec![],
                    states: vec![],
                }],
            };
            from_pipeline(
                &component("S", vec![], vec![]),
                &layout("S", node(parent, vec![], vec![child])),
                &style,
            )
            .unwrap()
            .output
        };

        // Nothing authored at all: the floor still applies.
        let bare = render(vec![sprop("padding", "8px")], "Row");
        assert!(
            bare.contains(".wrapContentWidth(unbounded = true)"),
            "an unannotated Row child must keep its width:\n{bare}"
        );

        // A COLUMN child is not in RowScope; the floor is about the main
        // axis, so it must not appear there.
        let col = render(vec![sprop("padding", "8px")], "Column");
        assert!(
            !col.contains("wrapContentWidth(unbounded = true)"),
            "a Column child must not be width-floored:\n{col}"
        );

        // `flex-grow` is the opposite request — absorb slack — so a
        // weighted child keeps its weight and takes no floor.
        let grows = render(vec![sprop("flex-grow", "1")], "Row");
        assert!(grows.contains(".weight(1f)"), "got:\n{grows}");
        assert!(
            !grows.contains("wrapContentWidth(unbounded = true)"),
            "a weighted child must not also be floored:\n{grows}"
        );
    }

    /// UI59 — the emitter and the drop reporter must give the SAME answer.
    ///
    /// Every case below is one where two separate notions drifted apart on
    /// the real product. The partition is the property: each authored part
    /// is either guarded or reported, never both and never neither.
    #[test]
    fn ui59_guard_and_drop_report_partition_every_authored_part() {
        let shrink = || {
            vec![StyleProp {
                name: "flex-shrink".to_string(),
                value: "0".to_string(),
            }]
        };
        let styled = |parts: Vec<(&str, Vec<StyleProp>)>| StyleDef {
            component_name: "S".to_string(),
            parts: parts
                .into_iter()
                .map(|(n, base)| PartStyle {
                    name: n.to_string(),
                    base,
                    transitions: vec![],
                    states: vec![],
                })
                .collect(),
        };
        let parted = |tag: &str, part: &str, children: Vec<LayoutNode>| {
            let mut n = node(tag, vec![], children);
            n.part_name = Some(part.to_string());
            n
        };
        let check = |root: LayoutNode, style: &StyleDef, part: &str| -> (bool, bool) {
            let out = from_pipeline(&component("S", vec![], vec![]), &layout("S", root.clone()), style)
                .unwrap()
                .output;
            let guarded = out.contains("wrapContentWidth(unbounded = true)");
            let reported = dropped_style_properties_in_layout(style, Some(&root))
                .iter()
                .any(|d| d.name == "flex-shrink" && d.part == part);
            (guarded, reported)
        };

        // A plain Row container child: guarded, so NOT reported.
        let style = styled(vec![("chip", shrink())]);
        let root = node("Row", vec![], vec![parted("Column", "chip", vec![])]);
        assert_eq!(check(root, &style, "chip"), (true, false), "plain Row child");

        // Inside a `For`: a meta-primitive emits no container, so this is
        // still a RowScope child. Omitting this dropped board-col's guard.
        let root = node(
            "Row",
            vec![],
            vec![node("For", vec![], vec![parted("Column", "chip", vec![])])],
        );
        assert_eq!(check(root, &style, "chip"), (true, false), "child of a For in a Row");

        // A LEAF is guarded too now. It was not when the floor lived only
        // in `emit_container`, and that gap was not theoretical: Trestle's
        // `Delete` button measured ZERO WIDTH at 1280 -- the declared
        // acceptance viewport -- in the Board view, with the schedule
        // `Text` joining it at 700.
        let root = node("Row", vec![], vec![parted("Text", "chip", vec![])]);
        assert_eq!(check(root, &style, "chip"), (true, false), "leaf Row child");

        // Not in a Row at all.
        let root = node("Column", vec![], vec![parted("Column", "chip", vec![])]);
        assert_eq!(check(root, &style, "chip"), (false, true), "Column child");

        // A wrapping Row lowers to FlowRow, whose children are NOT
        // RowScope children. Reading the raw tag here is what un-reported
        // parts the emitter had never guarded.
        let wrap_style = styled(vec![
            ("chip", shrink()),
            (
                "lane",
                vec![StyleProp {
                    name: "flex-wrap".to_string(),
                    value: "wrap".to_string(),
                }],
            ),
        ]);
        let root = parted("Row", "lane", vec![parted("Column", "chip", vec![])]);
        assert_eq!(
            check(root, &wrap_style, "chip"),
            (false, true),
            "a FlowRow child is not RowScope"
        );
    }

    /// UI79 — each authored edge draws on its own edge and nowhere else.
    ///
    /// Asserted as a SET. An emitter that drew all four edges for any
    /// single authored one — which is exactly what `Modifier.border`
    /// does, and why this had to be drawn rather than configured —
    /// passes every positive assertion on its own.
    #[test]
    fn ui79_each_authored_edge_draws_only_itself() {
        let render = |props: &[(&str, &str)]| {
            let style = StyleDef {
                component_name: "S".to_string(),
                parts: vec![PartStyle {
                    name: "row".to_string(),
                    base: props
                        .iter()
                        .map(|(n, v)| StyleProp {
                            name: n.to_string(),
                            value: v.to_string(),
                        })
                        .collect(),
                    transitions: vec![],
                    states: vec![],
                }],
            };
            let mut root = node("Column", vec![], vec![]);
            root.part_name = Some("row".to_string());
            from_pipeline(
                &component("S", vec![], vec![]),
                &layout("S", root),
                &style,
            )
            .unwrap()
            .output
        };

        // The control, rendered through the same path: no authored edge
        // means no drawBehind at all, not an empty one.
        let none = render(&[("padding", "8px")]);
        assert!(
            !none.contains("drawBehind"),
            "a part with no authored edge must draw nothing, got:\n{none}"
        );

        let cases = [
            ("border-top-width", "Offset(0f, 0f)", "Size(size.width, mosaicEdge)"),
            (
                "border-bottom-width",
                "Offset(0f, size.height - mosaicEdge)",
                "Size(size.width, mosaicEdge)",
            ),
            ("border-left-width", "Offset(0f, 0f)", "Size(mosaicEdge, size.height)"),
            (
                "border-right-width",
                "Offset(size.width - mosaicEdge, 0f)",
                "Size(mosaicEdge, size.height)",
            ),
        ];
        for (prop, offset, size_expr) in cases {
            let out = render(&[(prop, "1px")]);
            assert!(out.contains("drawBehind"), "{prop}: got\n{out}");
            assert!(out.contains(offset), "{prop} offset — got:\n{out}");
            assert!(out.contains(size_expr), "{prop} size — got:\n{out}");
            // Exactly ONE strip: the negative half.
            assert_eq!(
                out.matches("drawRect(color =").count(),
                1,
                "{prop} must draw one edge, not four — got:\n{out}"
            );
        }

        // All four together draw four strips, so the single-strip
        // assertion above is not passing merely because the emitter can
        // only ever produce one.
        let all = render(&[
            ("border-top-width", "1px"),
            ("border-right-width", "2px"),
            ("border-bottom-width", "3px"),
            ("border-left-width", "4px"),
        ]);
        assert_eq!(all.matches("drawRect(color =").count(), 4, "got:\n{all}");
    }

    /// UI79 — `border-top-left-radius` is a CORNER, not an edge, and must
    /// not be swallowed by the edge matcher. Its name splits into
    /// `top-left` + `radius`, which is exactly the shape that would fool
    /// a looser parse.
    #[test]
    fn ui79_a_corner_radius_is_not_an_edge() {
        assert!(per_edge_border("border-top-left-radius").is_none());
        assert!(per_edge_border("border-radius").is_none());
        assert!(per_edge_border("border-width").is_none());
        assert!(per_edge_border("border-bottom-style").is_none());
        assert_eq!(per_edge_border("border-bottom-width"), Some((2, "width")));
        assert_eq!(per_edge_border("border-left-color"), Some((3, "color")));
        // The style half is reported rather than drawn, so it must be
        // recognised by the reporter and NOT by the lowering.
        assert!(per_edge_border_style("border-bottom-style"));
        assert!(!per_edge_border_style("border-top-left-radius"));
    }

    #[test]
    fn solid_edge_style_is_consumed_only_with_a_positive_width() {
        let props = |width: &str| {
            vec![
                sprop("border-bottom-width", width),
                sprop("border-bottom-style", "solid"),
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

    /// UI61 — the axis reaches the modifier chain, and the
    /// `horizontalScroll` import appears only where it is used.
    ///
    /// The negative halves matter more than the positives here: Compose
    /// composes both axes by plain modifier chaining, so an emitter that
    /// simply appended `.horizontalScroll(..)` to the existing vertical
    /// chain would satisfy every positive assertion while turning
    /// `axis: horizontal` into `axis: both`.
    #[test]
    fn ui61_each_axis_chains_only_the_scroll_modifiers_it_names() {
        let render = |axis: Option<&str>| {
            let m = component("S", vec![slot("label", SlotType::Text, true)], vec![]);
            let props = axis
                .map(|a| {
                    vec![LayoutProp {
                        name: "axis".to_string(),
                        value: LayoutPropValue::Keyword(a.to_string()),
                    }]
                })
                .unwrap_or_default();
            let l = LayoutDef {
                component_name: "S".to_string(),
                root: LayoutNode {
                    tag: "HostScroll".to_string(),
                    part_name: None,
                    props,
                    children: vec![LayoutNode {
                        tag: "Text".to_string(),
                        part_name: None,
                        props: vec![LayoutProp {
                            name: "content".to_string(),
                            value: LayoutPropValue::SlotRef("label".to_string()),
                        }],
                        children: Vec::new(),
                    }],
                },
            };
            from_pipeline(&m, &l, &empty_style("S")).unwrap().output
        };

        // Default and explicit `vertical` are the same file.
        let vertical = render(None);
        assert_eq!(
            vertical,
            render(Some("vertical")),
            "an explicit `axis: vertical` must emit exactly the default"
        );
        assert!(vertical.contains(".verticalScroll(rememberScrollState())"));
        assert!(
            !vertical.contains("horizontalScroll"),
            "the vertical default must not scroll sideways, and must not import it, got:\n{vertical}"
        );

        let horizontal = render(Some("horizontal"));
        assert!(horizontal.contains(".horizontalScroll(rememberScrollState())"));
        assert!(
            horizontal.contains(".fillMaxWidth()"),
            "a horizontal-only viewport must bound its scroll axis without taking a Column's full height, got:\n{horizontal}"
        );
        assert!(
            !horizontal.contains(".fillMaxSize()"),
            "fillMaxSize starves later Column siblings of vertical space, got:\n{horizontal}"
        );
        assert!(
            horizontal.contains("import androidx.compose.foundation.horizontalScroll"),
            "a missing Kotlin import is a compile error, got:\n{horizontal}"
        );
        assert!(
            !horizontal.contains(".verticalScroll("),
            "`horizontal` means horizontal ONLY, got:\n{horizontal}"
        );

        let both = render(Some("both"));
        assert!(
            both.contains(".verticalScroll(rememberScrollState())")
                && both.contains(".horizontalScroll(rememberScrollState())"),
            "got:\n{both}"
        );
        // A vertical or two-axis viewport must occupy the available height.
        // A horizontal-only viewport is bounded by width above, while keeping
        // its content's intrinsic height so later Column siblings remain
        // measurable (#16949).
        for out in [&vertical, &both] {
            assert!(out.contains(".fillMaxSize()"), "got:\n{out}");
        }
    }

    fn scroll_kt(part_props: Vec<(&str, &str)>) -> String {
        let m = component("S", vec![slot("label", SlotType::Text, true)], vec![]);
        let l = LayoutDef {
            component_name: "S".to_string(),
            root: LayoutNode {
                tag: "HostScroll".to_string(),
                part_name: Some("viewport".to_string()),
                props: Vec::new(),
                children: vec![LayoutNode {
                    tag: "Text".to_string(),
                    part_name: None,
                    props: vec![LayoutProp {
                        name: "content".to_string(),
                        value: LayoutPropValue::SlotRef("label".to_string()),
                    }],
                    children: Vec::new(),
                }],
            },
        };
        let s = StyleDef {
            component_name: "S".to_string(),
            parts: vec![PartStyle {
                name: "viewport".to_string(),
                base: part_props.into_iter().map(|(n, v)| sprop(n, v)).collect(),
                transitions: vec![],
                states: vec![],
            }],
        };
        from_pipeline(&m, &l, &s).expect("emit ok").output
    }

    #[test]
    fn host_scroll_lowers_to_a_scrollable_column() {
        let out = scroll_kt(vec![]);
        assert!(
            out.contains(".verticalScroll(rememberScrollState())"),
            "got:\n{out}"
        );
        // Compose has no scrolling container composable -- scrolling is a
        // modifier on an ordinary one.
        assert!(out.contains("Column("), "got:\n{out}");
    }

    #[test]
    fn host_scroll_imports_only_when_used() {
        let with_scroll = scroll_kt(vec![]);
        assert!(with_scroll.contains("import androidx.compose.foundation.verticalScroll"));
        assert!(with_scroll.contains("import androidx.compose.foundation.rememberScrollState"));

        // A component with no viewport must not gain unused imports.
        let m = component("P", vec![], vec![]);
        let l = layout("P", node("Box", vec![], vec![]));
        let plain = from_pipeline(&m, &l, &empty_style("P"))
            .expect("emit ok")
            .output;
        assert!(!plain.contains("verticalScroll"), "got:\n{plain}");
        assert!(!plain.contains("rememberScrollState"), "got:\n{plain}");
    }

    #[test]
    fn the_viewports_own_styles_survive_and_apply_after_the_scroll() {
        // Routing HostScroll through emit_container rather than a bespoke
        // emitter is what keeps these working; the scroll must come FIRST so
        // the viewport can scroll its content before padding constrains it.
        let out = scroll_kt(vec![("padding", "12"), ("background", "#111111")]);
        let scroll = out.find(".verticalScroll(").expect("scroll");
        let padding = out.find(".padding(12.dp)").expect("padding");
        let background = out.find(".background(").expect("background");
        assert!(scroll < background, "got:\n{out}");
        assert!(scroll < padding, "got:\n{out}");
    }


    // ---- recursive section splitting (#14736) ------------------------

    /// Build a container with `n` children, each carrying enough emitted
    /// content that the section exceeds the split threshold.
    fn wide_column(n: usize) -> LayoutNode {
        LayoutNode {
            tag: "Column".to_string(),
            part_name: None,
            props: Vec::new(),
            children: (0..n)
                .map(|i| LayoutNode {
                    tag: "Text".to_string(),
                    part_name: None,
                    props: vec![LayoutProp {
                        name: "content".to_string(),
                        // Long enough that a few dozen of these cross
                        // MAX_SECTION_SOURCE_CHARS.
                        value: LayoutPropValue::String("x".repeat(900) + &i.to_string()),
                    }],
                    children: Vec::new(),
                })
                .collect(),
        }
    }

    fn split_output(root: LayoutNode) -> String {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root,
        };
        from_pipeline(&m, &l, &empty_style("X"))
            .expect("emit ok")
            .output
    }

    #[test]
    fn an_oversized_section_splits_into_sub_sections() {
        // Root Row with two children; the second is a wide Column big enough
        // that its section would exceed one JVM method.
        let root = LayoutNode {
            tag: "Row".to_string(),
            part_name: None,
            props: Vec::new(),
            children: vec![
                LayoutNode {
                    tag: "Text".to_string(),
                    part_name: None,
                    props: vec![LayoutProp {
                        name: "content".to_string(),
                        value: LayoutPropValue::String("small".to_string()),
                    }],
                    children: Vec::new(),
                },
                wide_column(60),
            ],
        };
        let out = split_output(root);

        assert!(out.contains("XSection1("), "got no Section1");
        assert!(
            out.contains("XSection1_0("),
            "oversized section did not split, got:\n{out}"
        );
    }

    #[test]
    fn a_small_section_is_not_split() {
        // The split must be driven by size, not by shape: a container with
        // many small children stays one function.
        let root = LayoutNode {
            tag: "Row".to_string(),
            part_name: None,
            props: Vec::new(),
            children: vec![
                LayoutNode {
                    tag: "Text".to_string(),
                    part_name: None,
                    props: vec![LayoutProp {
                        name: "content".to_string(),
                        value: LayoutPropValue::String("a".to_string()),
                    }],
                    children: Vec::new(),
                },
                LayoutNode {
                    tag: "Column".to_string(),
                    part_name: None,
                    props: Vec::new(),
                    children: (0..30)
                        .map(|_| LayoutNode {
                            tag: "Text".to_string(),
                            part_name: None,
                            props: vec![LayoutProp {
                                name: "content".to_string(),
                                value: LayoutPropValue::String("b".to_string()),
                            }],
                            children: Vec::new(),
                        })
                        .collect(),
                },
            ],
        };
        let out = split_output(root);
        assert!(out.contains("XSection1("), "got:\n{out}");
        assert!(!out.contains("XSection1_0("), "small section should not split");
    }

    #[test]
    fn splitting_descends_through_a_single_child_wrapper() {
        // A scroll viewport wrapping the wide content is exactly TaskApp's
        // shape. Requiring more than one child here made the wrapper a hard
        // stop with the whole subtree still inside it (#14736).
        let root = LayoutNode {
            tag: "Row".to_string(),
            part_name: None,
            props: Vec::new(),
            children: vec![
                LayoutNode {
                    tag: "Text".to_string(),
                    part_name: None,
                    props: vec![LayoutProp {
                        name: "content".to_string(),
                        value: LayoutPropValue::String("small".to_string()),
                    }],
                    children: Vec::new(),
                },
                LayoutNode {
                    tag: "HostScroll".to_string(),
                    part_name: None,
                    props: Vec::new(),
                    children: vec![wide_column(60)],
                },
            ],
        };
        let out = split_output(root);

        assert!(
            out.contains("XSection1_0("),
            "did not descend through the scroll wrapper, got:\n{out}"
        );
        // The viewport keeps its scroll modifier while its children move out.
        assert!(out.contains(".verticalScroll(rememberScrollState())"), "got:\n{out}");
    }


    #[test]
    fn a_split_preserves_the_inherited_text_cascade() {
        // A split boundary must not sever style inheritance. `HostTable`
        // establishes a sheet text style for its descendants; if the
        // sub-section is emitted with a fresh context instead of the
        // inherited one, that colour silently stops reaching the text --
        // which is exactly what CI's control-contract check caught, as
        // `Text(err, color = …)` coming back as a bare `Text(text = err)`.
        let sheet = LayoutNode {
            tag: "HostTable".to_string(),
            part_name: Some("sheet".to_string()),
            props: Vec::new(),
            children: vec![wide_column(60)],
        };
        let root = LayoutNode {
            tag: "Row".to_string(),
            part_name: None,
            props: Vec::new(),
            children: vec![
                LayoutNode {
                    tag: "Text".to_string(),
                    part_name: None,
                    props: vec![LayoutProp {
                        name: "content".to_string(),
                        value: LayoutPropValue::String("small".to_string()),
                    }],
                    children: Vec::new(),
                },
                sheet,
            ],
        };
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root,
        };
        let s = StyleDef {
            component_name: "X".to_string(),
            parts: vec![PartStyle {
                name: "sheet".to_string(),
                base: vec![sprop("color", "#f1ebe1")],
                transitions: vec![],
                states: vec![],
            }],
        };
        let out = from_pipeline(&m, &l, &s).expect("emit ok").output;

        assert!(out.contains("XSection1_0("), "expected the sheet to split");
        // The inherited colour must still reach the text inside the split.
        assert!(
            out.contains("Color(0xFFF1EBE1)"),
            "inherited text colour lost across the split, got:\n{out}"
        );
    }


    #[test]
    fn host_input_disabled_lowers_to_enabled_false() {
        // UI58 — Compose spells it `enabled`, so the bound expression is
        // negated. Distinct from `readOnly`, which keeps focus (#14772).
        let m = component("F", vec![slot("off", SlotType::Bool, false)], vec![]);
        let l = layout(
            "F",
            node(
                "HostInput",
                vec![
                    LayoutProp {
                        name: "value".into(),
                        value: LayoutPropValue::String("q".into()),
                    },
                    LayoutProp {
                        name: "disabled".into(),
                        value: LayoutPropValue::SlotRef("off".into()),
                    },
                ],
                vec![],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("F")).expect("emit ok").output;
        assert!(out.contains("enabled = !_mosaicTruthy(off)"), "got:\n{out}");
    }


    /// #14798 — a scroll region fills the space it is given.
    ///
    /// `.verticalScroll` alone leaves the container wrapping its CONTENT,
    /// which is wrong twice: a scroller sized to its own content has nothing
    /// to scroll within, and whatever the content does not cover stays
    /// unpainted. TaskApp rendered its whole UI into the top ~250px of a 900px
    /// window and left the rest white -- not even the theme background.
    #[test]
    fn host_scroll_fills_its_viewport_before_scrolling() {
        let m = component("F", vec![], vec![]);
        let l = layout(
            "F",
            node("HostScroll", vec![], vec![node("Text", vec![], vec![])]),
        );
        let out = from_pipeline(&m, &l, &empty_style("F"))
            .expect("emit ok")
            .output;

        // Order matters: fill the space, THEN scroll within it.
        let Some(fill) = out.find(".fillMaxSize()") else {
            panic!("no fillMaxSize in:\n{out}")
        };
        let Some(scroll) = out.find(".verticalScroll(rememberScrollState())") else {
            panic!("no verticalScroll in:\n{out}")
        };
        assert!(
            fill < scroll,
            "fillMaxSize must precede verticalScroll, got:\n{out}"
        );

        // Emitting the modifier without its import is Kotlin that does not
        // compile -- the same shape as the XAML Not() helper in #14793.
        assert!(
            out.contains("import androidx.compose.foundation.layout.fillMaxSize"),
            "fillMaxSize emitted without its import, got:\n{out}"
        );
    }

    /// #14795 — the width default is not an ALTERNATIVE to styling.
    ///
    /// `fillMaxWidth()` is what a container gets when nothing says otherwise.
    /// Writing it as an either/or against the style chain meant authoring any
    /// unrelated property -- a background, a border, a padding -- silently
    /// cancelled the default and let the container shrink to its content. The
    /// author asked for a colour and lost their layout.
    #[test]
    fn an_unrelated_style_property_does_not_cancel_fill_max_width() {
        let m = component("F", vec![], vec![]);
        let mut styled = node("Row", vec![], vec![node("Text", vec![], vec![])]);
        styled.part_name = Some("r".to_string());
        let l = layout("F", styled);

        let mut sheet = empty_style("F");
        sheet
            .parts
            .push(part("r", vec![sprop("background", "#ff0000")], vec![]));

        let out = from_pipeline(&m, &l, &sheet).expect("emit ok").output;
        // Pin the Row's OWN chain, not merely that the string appears
        // somewhere in the file -- the import line and any other container
        // would satisfy a looser match.
        assert!(
            out.contains("modifier = Modifier.fillMaxWidth()\n            .background("),
            "a background cancelled the width default, got:\n{out}"
        );
    }

    /// The other half: a chain that DOES decide the width keeps its own answer,
    /// and the default is not prepended in front of it.
    #[test]
    fn a_chain_that_sets_its_own_width_keeps_it() {
        let m = component("F", vec![], vec![]);
        let mut styled = node("Row", vec![], vec![node("Text", vec![], vec![])]);
        styled.part_name = Some("r".to_string());
        let l = layout("F", styled);

        let mut sheet = empty_style("F");
        sheet
            .parts
            .push(part("r", vec![sprop("width", "236px")], vec![]));

        let out = from_pipeline(&m, &l, &sheet).expect("emit ok").output;
        assert!(out.contains(".width(236.dp)"), "got:\n{out}");
        assert!(
            !out.contains("fillMaxWidth().width("),
            "the default was prepended in front of an explicit width, got:\n{out}"
        );
    }


    /// #14810 — `font-weight` was discarded: 48 occurrences in TaskApp, every
    /// bold label rendered at regular weight.
    ///
    /// Not a missing modifier. Compose's `Text` takes `fontWeight` as an
    /// ARGUMENT, so it threads through the text style rather than the box
    /// modifier chain -- the same shape as the `gap` problem in #14804.
    #[test]
    fn font_weight_threads_through_the_text_style() {
        let m = component("F", vec![], vec![]);
        let mut n = node("Box", vec![], vec![node("Text", vec![], vec![])]);
        n.part_name = Some("label".to_string());
        let l = layout("F", n);

        let mut sheet = empty_style("F");
        sheet
            .parts
            .push(part("label", vec![sprop("font-weight", "bold")], vec![]));

        let out = from_pipeline(&m, &l, &sheet).expect("emit ok").output;
        assert!(out.contains("fontWeight = FontWeight.Bold"), "got:\n{out}");
        assert!(
            out.contains("import androidx.compose.ui.text.font.FontWeight"),
            "FontWeight emitted without its import, got:\n{out}"
        );
    }

    /// CSS numbers map to Compose's named constants where they exist, because
    /// the generated Kotlin is meant to be read.
    #[test]
    fn numeric_font_weights_map_to_named_constants() {
        assert_eq!(
            compose_font_weight("500").as_deref(),
            Some("FontWeight.Medium")
        );
        assert_eq!(
            compose_font_weight("600").as_deref(),
            Some("FontWeight.SemiBold")
        );
        assert_eq!(
            compose_font_weight("normal").as_deref(),
            Some("FontWeight.Normal")
        );
        assert_eq!(
            compose_font_weight("bold").as_deref(),
            Some("FontWeight.Bold")
        );
        // Off the hundreds, but still a legal weight.
        assert_eq!(
            compose_font_weight("450").as_deref(),
            Some("FontWeight(450)")
        );
    }

    /// `lighter`/`bolder` are RELATIVE to the inherited weight, and this
    /// lowering has no inherited value to resolve them against. Guessing
    /// Light/Bold would be wrong for any parent that is not already normal, so
    /// they stay unmapped and fall through to the drop report instead.
    #[test]
    fn relative_font_weights_are_not_guessed_at() {
        assert_eq!(compose_font_weight("lighter"), None);
        assert_eq!(compose_font_weight("bolder"), None);
        assert_eq!(compose_font_weight("chunky"), None);
        assert_eq!(compose_font_weight("0"), None);
        assert_eq!(compose_font_weight("1200"), None);
    }

    /// #14708 — `opacity` is what UI57's `state disabled` treatment is built
    /// on, so dropping it meant a disabled control dimmed on five backends and
    /// not on this one.
    #[test]
    fn opacity_lowers_to_alpha() {
        let m = component("F", vec![], vec![]);
        let mut n = node("Box", vec![], vec![node("Text", vec![], vec![])]);
        n.part_name = Some("b".to_string());
        let l = layout("F", n);
        let mut sheet = empty_style("F");
        sheet
            .parts
            .push(part("b", vec![sprop("opacity", "0.4")], vec![]));

        let out = from_pipeline(&m, &l, &sheet).expect("emit ok").output;
        assert!(out.contains(".alpha(0.4f)"), "got:\n{out}");
        assert!(
            out.contains("import androidx.compose.ui.draw.alpha"),
            "alpha emitted without its import, got:\n{out}"
        );
    }

    /// The Float suffix belongs on each VALUE, not on the assembled
    /// expression.
    ///
    /// A state-layered opacity becomes `(if (..) 0.4 else 1)`, and Kotlin
    /// cannot suffix a parenthesised expression — `(...)f` does not parse.
    /// This is the form that matters, because the value worth reading is
    /// almost always state-layered (`state disabled { opacity : .. }`), and
    /// the bug was invisible to every string assertion until the generated
    /// Kotlin was actually compiled.
    #[test]
    fn a_state_layered_opacity_suffixes_each_value_not_the_expression() {
        let m = component("F", vec![slot("disabled", SlotType::Bool, false)], vec![]);
        let mut n = node("Box", vec![], vec![node("Text", vec![], vec![])]);
        n.part_name = Some("b".to_string());
        let l = layout("F", n);

        let mut sheet = empty_style("F");
        sheet.parts.push(part(
            "b",
            vec![sprop("opacity", "1")],
            // Slot-bound, the way UI57 binds a built-in state name to a bool
            // slot -- an unbound state produces no conditional at all, which
            // is what this test needs to exercise.
            vec![StateStyle {
                slot: Some("disabled".to_string()),
                slot_is_bool: true,
                state: "disabled".to_string(),
                transitions: vec![],
                props: vec![sprop("opacity", "0.4")],
            }],
        ));

        let out = from_pipeline(&m, &l, &sheet).expect("emit ok").output;
        assert!(out.contains("0.4f"), "got:\n{out}");
        assert!(
            !out.contains(")f)"),
            "the Float suffix landed on the expression instead of the values, \
             which is not valid Kotlin, got:\n{out}"
        );
    }

    /// #14810 — `border-radius` was discarded entirely: 318 occurrences in
    /// TaskApp, every rounded surface rendered square, and the strict
    /// native-complete profile reported zero degradations throughout.
    ///
    /// The shape must reach every modifier that takes one. Passing it to only
    /// some is visibly wrong in a different way each time: a rounded
    /// background inside a square border, a rounded card casting a square
    /// shadow, or rounded chrome with content spilling past the corners.
    #[test]
    fn border_radius_reaches_every_modifier_that_takes_a_shape() {
        let m = component("F", vec![], vec![]);
        let mut n = node("Box", vec![], vec![node("Text", vec![], vec![])]);
        n.part_name = Some("card".to_string());
        let l = layout("F", n);

        let mut sheet = empty_style("F");
        sheet.parts.push(part(
            "card",
            vec![
                sprop("border-radius", "8px"),
                sprop("background", "#ff0000"),
                sprop("border-width", "1px"),
                sprop("border-color", "#00ff00"),
            ],
            vec![],
        ));

        let out = from_pipeline(&m, &l, &sheet).expect("emit ok").output;
        assert!(out.contains(".clip(RoundedCornerShape(8.dp))"), "got:\n{out}");
        assert!(
            out.contains("background(Color(0xFFFF0000), RoundedCornerShape(8.dp))"),
            "a rounded box with a SQUARE background, got:\n{out}"
        );
        assert!(
            out.contains("border(1.dp, Color(0xFF00FF00), RoundedCornerShape(8.dp))"),
            "a rounded box with a SQUARE border, got:\n{out}"
        );
        // Emitting the shape without its import is Kotlin that does not
        // compile -- the same shape as the XAML Not() helper in #14793.
        assert!(
            out.contains("import androidx.compose.foundation.shape.RoundedCornerShape")
                && out.contains("import androidx.compose.ui.draw.clip"),
            "shape emitted without its imports, got:\n{out}"
        );
    }

    /// No authored radius means no shape argument anywhere -- the square case
    /// must stay byte-identical, so this cannot quietly round everything.
    #[test]
    fn without_a_radius_nothing_gains_a_shape() {
        let m = component("F", vec![], vec![]);
        let mut n = node("Box", vec![], vec![node("Text", vec![], vec![])]);
        n.part_name = Some("plain".to_string());
        let l = layout("F", n);

        let mut sheet = empty_style("F");
        sheet
            .parts
            .push(part("plain", vec![sprop("background", "#ff0000")], vec![]));

        let out = from_pipeline(&m, &l, &sheet).expect("emit ok").output;
        assert!(out.contains(".background(Color(0xFFFF0000))"), "got:\n{out}");
        assert!(!out.contains("RoundedCornerShape("), "got:\n{out}");
        assert!(!out.contains(".clip("), "got:\n{out}");
    }

    // ---- directional padding (#14709) --------------------------------

    fn padding_kt(props: Vec<(&str, &str)>) -> String {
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
                base: props.into_iter().map(|(n, v)| sprop(n, v)).collect(),
                transitions: vec![],
                states: vec![],
            }],
        };
        from_pipeline(&m, &l, &s).expect("emit ok").output
    }

    #[test]
    fn uniform_padding_still_collapses_to_one_argument() {
        let out = padding_kt(vec![("padding", "8")]);
        assert!(out.contains(".padding(8.dp)"), "got:\n{out}");
        // The per-edge form must not appear for a symmetric part -- that is
        // what keeps existing components byte-identical.
        assert!(!out.contains(".padding(start"), "got:\n{out}");
    }

    #[test]
    fn directional_padding_overrides_the_shorthand_per_css() {
        let out = padding_kt(vec![("padding", "8"), ("padding-top", "20")]);
        assert!(
            out.contains(".padding(start = 8.dp, top = 20.dp, end = 8.dp, bottom = 8.dp)"),
            "got:\n{out}"
        );
    }

    #[test]
    fn the_shorthand_wins_when_authored_after_a_directional_property() {
        // Resolved by source order, exactly as CSS does.
        let out = padding_kt(vec![("padding-top", "20"), ("padding", "8")]);
        assert!(out.contains(".padding(8.dp)"), "got:\n{out}");
        assert!(!out.contains("20"), "got:\n{out}");
    }

    #[test]
    fn left_and_right_lower_to_start_and_end() {
        let out = padding_kt(vec![("padding-left", "4"), ("padding-right", "12")]);
        // Direction-aware, so a right-to-left layout mirrors them.
        assert!(out.contains("start = 4.dp"), "got:\n{out}");
        assert!(out.contains("end = 12.dp"), "got:\n{out}");
    }

    #[test]
    fn an_unauthored_edge_is_omitted_rather_than_passed_as_zero() {
        // The overload already defaults an unnamed edge to 0.dp; naming it
        // would claim the stylesheet asked for something it did not.
        let out = padding_kt(vec![("padding-top", "6")]);
        assert!(out.contains(".padding(top = 6.dp)"), "got:\n{out}");
        assert!(!out.contains("start ="), "got:\n{out}");
        assert!(!out.contains("bottom ="), "got:\n{out}");
    }

    #[test]
    fn four_equal_directional_values_collapse_to_the_uniform_form() {
        let out = padding_kt(vec![
            ("padding-top", "6"),
            ("padding-bottom", "6"),
            ("padding-left", "6"),
            ("padding-right", "6"),
        ]);
        assert!(out.contains(".padding(6.dp)"), "got:\n{out}");
        assert!(!out.contains("start ="), "got:\n{out}");
    }

    /// #14804 — `gap` reached the lattice IR and died at the emitter.
    ///
    /// 178 declarations across 27 stylesheets, dropped in silence: the strict
    /// native-complete profile still reported zero degradations. In the
    /// rendered app it showed up as adjacent text running together, because
    /// two Texts sat in a row whose spacing had been thrown away.
    #[test]
    fn gap_lowers_to_a_column_arrangement() {
        let m = component("F", vec![], vec![]);
        let mut n = node("Column", vec![], vec![node("Text", vec![], vec![])]);
        n.part_name = Some("c".to_string());
        let l = layout("F", n);
        let mut sheet = empty_style("F");
        sheet.parts.push(part("c", vec![sprop("gap", "8px")], vec![]));

        let out = from_pipeline(&m, &l, &sheet).expect("emit ok").output;
        assert!(
            out.contains("verticalArrangement = Arrangement.spacedBy(8.dp)"),
            "got:\n{out}"
        );
        assert!(
            out.contains("import androidx.compose.foundation.layout.Arrangement"),
            "Arrangement emitted without its import, got:\n{out}"
        );
    }

    /// Compose names the AXIS in the argument, so the same authored `gap`
    /// means a different argument per container.
    #[test]
    fn gap_lowers_to_a_row_arrangement_on_the_other_axis() {
        let m = component("F", vec![], vec![]);
        let mut n = node("Row", vec![], vec![node("Text", vec![], vec![])]);
        n.part_name = Some("r".to_string());
        let l = layout("F", n);
        let mut sheet = empty_style("F");
        sheet.parts.push(part("r", vec![sprop("gap", "12px")], vec![]));

        let out = from_pipeline(&m, &l, &sheet).expect("emit ok").output;
        assert!(
            out.contains("horizontalArrangement = Arrangement.spacedBy(12.dp)"),
            "got:\n{out}"
        );
        assert!(!out.contains("verticalArrangement"), "got:\n{out}");
    }

    // ===================================================================
    // UI60 (#14828) -- `Box` is a flow container, `Stack` is the z-axis one.
    //
    // The bug was that BOTH lowered to Compose's `Box`, which overlays. A
    // fix that leaves them identical has not fixed anything, so every test
    // here checks the pair rather than one of them.
    // ===================================================================

    #[test]
    fn box_lowers_to_a_flow_container_and_stack_keeps_overlaying() {
        let m = component("F", vec![], vec![]);

        let flow = from_pipeline(
            &m,
            &layout(
                "F",
                node(
                    "Box",
                    vec![],
                    vec![node("Text", vec![], vec![]), node("Text", vec![], vec![])],
                ),
            ),
            &empty_style("F"),
        )
        .expect("emit ok")
        .output;

        let overlay = from_pipeline(
            &m,
            &layout(
                "F",
                node(
                    "Stack",
                    vec![],
                    vec![node("Text", vec![], vec![]), node("Text", vec![], vec![])],
                ),
            ),
            &empty_style("F"),
        )
        .expect("emit ok")
        .output;

        assert!(
            flow.contains("Column(modifier = Modifier.fillMaxWidth())"),
            "Box must lower to a flow container, got:\n{flow}"
        );
        assert!(
            overlay.contains("Box(modifier = Modifier.fillMaxWidth())"),
            "Stack must keep Compose's overlaying Box, got:\n{overlay}"
        );
        // The pair, not either alone. Identical output IS the bug.
        assert_ne!(
            flow, overlay,
            "Box and Stack lowered to the same thing -- that is #14828"
        );
    }

    #[test]
    fn a_nested_box_flows_and_a_nested_stack_overlays() {
        // The root and the nested paths pick their composable in TWO
        // different places (`root_container_context` and the `match
        // node.tag` in `emit_node`). Fixing one and not the other would
        // leave a root Box overlaying while every nested one flowed, which
        // no single-node test would catch.
        let m = component("F", vec![], vec![]);
        let out = from_pipeline(
            &m,
            &layout(
                "F",
                node(
                    "Row",
                    vec![],
                    vec![
                        node("Box", vec![], vec![node("Text", vec![], vec![])]),
                        node("Stack", vec![], vec![node("Text", vec![], vec![])]),
                    ],
                ),
            ),
            &empty_style("F"),
        )
        .expect("emit ok")
        .output;

        assert!(out.contains("Column("), "nested Box must flow, got:\n{out}");
        assert!(out.contains("Box("), "nested Stack must overlay, got:\n{out}");
    }

    #[test]
    fn a_root_stack_overlays_rather_than_falling_through_to_column() {
        // Found by the same audit, and a bug in its own right: `Stack` was
        // not named in `root_container_context` at all, so it fell through
        // to `_ => Column`. A root-level Stack laid its children out in flow
        // -- the exact opposite of a nested Stack, from one source tree.
        let m = component("F", vec![], vec![]);
        let out = from_pipeline(
            &m,
            &layout(
                "F",
                node(
                    "Stack",
                    vec![],
                    vec![node("Text", vec![], vec![]), node("Text", vec![], vec![])],
                ),
            ),
            &empty_style("F"),
        )
        .expect("emit ok")
        .output;
        assert!(
            out.contains("Box(modifier = Modifier.fillMaxWidth())"),
            "got:\n{out}"
        );
    }

    // ===================================================================
    // A HostTable's focus and accessible name -- #14843.
    // ===================================================================

    fn table_with(props: Vec<LayoutProp>) -> LayoutNode {
        let mut t = row_header_table();
        t.props = props;
        t
    }

    #[test]
    fn an_authored_a11y_label_joins_the_collection_semantics_block() {
        // One block, not two. Two `semantics { }` modifiers on the same node
        // do NOT merge -- the later replaces the earlier -- and the collection
        // info is the half that would be lost.
        let m = component("F", vec![], vec![]);
        let l = layout(
            "F",
            table_with(vec![LayoutProp {
                name: "a11y-label".into(),
                value: LayoutPropValue::String("Data table".into()),
            }]),
        );
        let out = from_pipeline(&m, &l, &empty_style("F"))
            .expect("emit ok")
            .output;
        assert!(
            out.contains("collectionInfo = CollectionInfo(")
                && out.contains("contentDescription = \"Data table\""),
            "got:\n{out}"
        );
        // ONE block on the table root. The per-cell `collectionItemInfo`
        // blocks are separate nodes and legitimately their own.
        assert_eq!(
            out.matches("collectionInfo = CollectionInfo(").count(),
            1,
            "got:\n{out}"
        );
    }

    #[test]
    fn focusable_true_emits_the_modifier_and_false_emits_nothing() {
        let m = component("F", vec![], vec![]);
        let on = from_pipeline(
            &m,
            &layout(
                "F",
                table_with(vec![LayoutProp {
                    name: "focusable".into(),
                    value: LayoutPropValue::Keyword("true".into()),
                }]),
            ),
            &empty_style("F"),
        )
        .expect("ok")
        .output;
        assert!(on.contains(".focusable()"), "got:\n{on}");

        // `focusable: false` is the default; emitting a modifier for it would
        // add a call that changes nothing.
        let off = from_pipeline(
            &m,
            &layout(
                "F",
                table_with(vec![LayoutProp {
                    name: "focusable".into(),
                    value: LayoutPropValue::Keyword("false".into()),
                }]),
            ),
            &empty_style("F"),
        )
        .expect("ok")
        .output;
        assert!(!off.contains(".focusable()"), "got:\n{off}");
    }

    #[test]
    fn focusable_carries_its_import_even_with_no_drag_and_drop() {
        // The import used to sit inside the drag-and-drop block, so a table
        // authoring `focusable: true` emitted the modifier with no import and
        // the generated Kotlin did not compile. The emitter tests were happy;
        // only kotlinc caught it -- the same shape as the XAML `Not()` helper
        // (#14793) and `fillMaxSize` (#14798).
        let m = component("F", vec![], vec![]);
        let out = from_pipeline(
            &m,
            &layout(
                "F",
                table_with(vec![LayoutProp {
                    name: "focusable".into(),
                    value: LayoutPropValue::Keyword("true".into()),
                }]),
            ),
            &empty_style("F"),
        )
        .expect("ok")
        .output;
        assert!(
            out.contains("import androidx.compose.foundation.focusable"),
            "got:\n{out}"
        );
        assert!(!out.contains("dragAndDropTarget"), "no drag-and-drop here");
    }

    #[test]
    fn focus_semantics_track_the_recognised_table_shape() {
        // The reporter asks this exact question, so it cannot drift from what
        // is emitted (#14810's lesson, applied to a capability rather than a
        // style property).
        assert!(host_table_has_focus_semantics(&row_header_table()));
        let mut ragged = row_header_table();
        ragged.children[1].children[0].children[0].children.remove(0);
        assert!(!host_table_has_focus_semantics(&ragged));
    }

    // ===================================================================
    // A row-header table gets native collection semantics -- #14843.
    // ===================================================================

    /// A `RowHeaderGrid`-shaped HostTable: each row opens with a fixed cell
    /// before the `For`, which the predicate used to reject outright.
    fn row_header_table() -> LayoutNode {
        let cell = || box_part_node("c", vec![node("Text", vec![], vec![])]);
        let for_cells = |as_name: &str, idx: &str, coll: &str| LayoutNode {
            tag: "For".into(),
            part_name: None,
            props: vec![
                LayoutProp {
                    name: "each".into(),
                    value: LayoutPropValue::SlotRef(coll.into()),
                },
                LayoutProp {
                    name: "as".into(),
                    value: LayoutPropValue::Keyword(as_name.into()),
                },
                LayoutProp {
                    name: "index".into(),
                    value: LayoutPropValue::Keyword(idx.into()),
                },
            ],
            children: vec![cell()],
        };
        node(
            "HostTable",
            vec![],
            vec![
                node(
                    "HostTableHead",
                    vec![],
                    vec![node(
                        "Row",
                        vec![],
                        vec![cell(), for_cells("h", "ch", "column-headers")],
                    )],
                ),
                node(
                    "HostTableBody",
                    vec![],
                    vec![LayoutNode {
                        tag: "For".into(),
                        part_name: None,
                        props: vec![
                            LayoutProp {
                                name: "each".into(),
                                value: LayoutPropValue::SlotRef("viewport-rows".into()),
                            },
                            LayoutProp {
                                name: "as".into(),
                                value: LayoutPropValue::Keyword("row".into()),
                            },
                            LayoutProp {
                                name: "index".into(),
                                value: LayoutPropValue::Keyword("r".into()),
                            },
                        ],
                        children: vec![node(
                            "Row",
                            vec![],
                            vec![cell(), for_cells("v", "c", "row")],
                        )],
                    }],
                ),
            ],
        )
    }

    fn box_part_node(part: &str, children: Vec<LayoutNode>) -> LayoutNode {
        LayoutNode {
            tag: "Box".into(),
            part_name: Some(part.to_string()),
            props: vec![],
            children,
        }
    }

    #[test]
    fn the_leading_cell_of_each_row_gets_its_own_semantics() {
        // `corner` and `row-header` are two of the four authored
        // `table-cell-role` values, and they live on the fixed cell that
        // opens a row -- outside the `For`. `in_loop` is what advances the
        // scope to a cell, so that cell never entered one: `column-header`
        // and `data` got `collectionItemInfo` and these two got nothing at
        // all (#14843).
        let m = component("F", vec![], vec![]);
        let out = from_pipeline(
            &m,
            &layout("F", row_header_table()),
            &empty_style("F"),
        )
        .expect("emit ok")
        .output;
        assert_eq!(
            out.matches("columnIndex = 0, columnSpan = 1").count(),
            2,
            "the header corner and the body row-header each take column 0, got:\n{out}"
        );
    }

    #[test]
    fn a_body_row_header_is_a_heading_and_the_corner_is_not() {
        // A body-row leading cell labels its row -- `heading()` is the
        // nearest thing Compose has to React's `scope="row"`. The header
        // row's corner labels nothing, so it gets position only.
        let m = component("F", vec![], vec![]);
        let out = from_pipeline(
            &m,
            &layout("F", row_header_table()),
            &empty_style("F"),
        )
        .expect("emit ok")
        .output;
        assert!(
            out.contains("columnIndex = 0, columnSpan = 1); heading()"),
            "the row-header must be a heading, got:\n{out}"
        );
        assert!(
            out.contains("rowIndex = 0, rowSpan = 1, columnIndex = 0, columnSpan = 1) }"),
            "the corner must carry position without heading(), got:\n{out}"
        );
    }

    #[test]
    fn a_plain_grid_has_no_leading_cell_semantics() {
        // The offset and the leading scope are both conditional: a `Grid`
        // opens its rows with the `For` itself, so nothing should claim
        // column 0 beyond the loop's own first iteration.
        let mut plain = row_header_table();
        plain.children[0].children[0].children.remove(0);
        plain.children[1].children[0].children[0].children.remove(0);
        let m = component("F", vec![], vec![]);
        let out = from_pipeline(&m, &layout("F", plain), &empty_style("F"))
            .expect("emit ok")
            .output;
        assert!(
            !out.contains("columnIndex = 0, columnSpan = 1"),
            "got:\n{out}"
        );
    }

    #[test]
    fn a_row_header_table_is_recognised() {
        // The predicate required EXACTLY one child per row, so VisiCalc's
        // table -- the only HostTable in the product -- got no collectionInfo
        // and no collectionItemInfo at all, and reported
        // `accessibility.table-semantics-missing`.
        assert!(host_table_has_native_semantics(&row_header_table()));
    }

    #[test]
    fn the_leading_cell_is_counted_as_a_column() {
        // A screen reader told the sheet has one fewer column than each row
        // has cells is worse than one told nothing.
        let table = row_header_table();
        let shape = compose_semantic_table_shape(&table).expect("recognised");
        assert!(shape.leading_cell);
    }

    #[test]
    fn a_ragged_table_is_rejected_rather_than_indexed_wrongly() {
        // A header with a corner cell and body rows without one would put
        // half the cells one column off. Refusing is the honest answer.
        let mut ragged = row_header_table();
        let body_for = &mut ragged.children[1].children[0];
        body_for.children[0].children.remove(0);
        assert!(!host_table_has_native_semantics(&ragged));
    }

    #[test]
    fn a_plain_grid_keeps_unoffset_column_indices() {
        // The offset must be conditional: `Grid` has no leading cell and its
        // loop index IS the column index. Widening that silently would move
        // every cell in every plain table one column right.
        let mut plain = row_header_table();
        plain.children[0].children[0].children.remove(0);
        plain.children[1].children[0].children[0].children.remove(0);
        let shape = compose_semantic_table_shape(&plain).expect("recognised");
        assert!(!shape.leading_cell);
    }

    // ===================================================================
    // max-width -- #14833.
    // ===================================================================

    fn max_width_chain(props: Vec<StyleProp>) -> String {
        let m = component("F", vec![], vec![]);
        let mut n = node("Box", vec![], vec![node("Text", vec![], vec![])]);
        n.part_name = Some("b".to_string());
        let l = layout("F", n);
        let mut sheet = empty_style("F");
        sheet.parts.push(part("b", props, vec![]));
        from_pipeline(&m, &l, &sheet).expect("emit ok").output
    }

    #[test]
    fn max_width_caps_then_fills_and_the_order_is_not_symmetric() {
        // The order here is the whole fix, and the reverse looked equally
        // correct: `.fillMaxWidth()` first pins minWidth = maxWidth = the
        // incoming max, after which `.widthIn(max = ..)` cannot lower the max
        // below that min -- Compose coerces and the floor wins. Engram's
        // screens rendered at the full 1208px with the modifier present in
        // the emitted Kotlin, which is why this asserts the SEQUENCE and not
        // just that both appear.
        let out = max_width_chain(vec![sprop("max-width", "980px")]);
        let cap = out.find(".widthIn(max = 980.dp)").expect("cap emitted");
        let fill = out.find(".fillMaxWidth()").expect("fill emitted");
        assert!(
            cap < fill,
            "widthIn must precede fillMaxWidth, or the cap does nothing:\n{out}"
        );
    }

    #[test]
    fn a_capped_container_still_fills_up_to_the_cap() {
        // Without the fill the container wraps its CONTENT, which is also
        // wrong: in CSS a block with `max-width: 980px` fills its parent up
        // to 980. A ceiling is not a width.
        let out = max_width_chain(vec![sprop("max-width", "980px")]);
        assert!(out.contains(".fillMaxWidth()"), "got:\n{out}");
    }

    #[test]
    fn max_width_carries_its_import() {
        let out = max_width_chain(vec![sprop("max-width", "980px")]);
        assert!(
            out.contains("import androidx.compose.foundation.layout.widthIn"),
            "got:\n{out}"
        );
    }

    #[test]
    fn a_consumed_max_width_is_not_also_reported_as_dropped() {
        // Reporter and lowering must ask the same question (#14810).
        let mut sheet = empty_style("F");
        sheet.parts.push(part("b", vec![sprop("max-width", "980px")], vec![]));
        let drops = dropped_style_properties(&sheet);
        let names: Vec<&str> = drops.iter().map(|d| d.name.as_str()).collect();
        assert!(!names.contains(&"max-width"), "got: {names:?}");
    }

    #[test]
    fn no_alignment_is_invented_alongside_the_cap() {
        // The six backends that already lower `max-width` -- html, react,
        // webcomponent, SwiftUI, Qt and XAML -- emit no centring with it, so
        // the capped box sits at its parent's start. Measured on a minimal
        // probe rather than assumed. Adding an alignment here would make
        // Compose disagree with all six.
        let out = max_width_chain(vec![sprop("max-width", "980px")]);
        assert!(!out.contains("horizontalAlignment"), "got:\n{out}");
        assert!(!out.contains("contentAlignment"), "got:\n{out}");
    }

    // ===================================================================
    // min-height -- #14837.
    // ===================================================================

    fn min_height_chain(value: &str) -> String {
        let m = component("F", vec![], vec![]);
        let mut n = node("Box", vec![], vec![node("Text", vec![], vec![])]);
        n.part_name = Some("b".to_string());
        let l = layout("F", n);
        let mut sheet = empty_style("F");
        sheet.parts.push(part("b", vec![sprop("min-height", value)], vec![]));
        from_pipeline(&m, &l, &sheet).expect("emit ok").output
    }

    #[test]
    fn min_height_100vh_fills_the_parent() {
        // Three products author this on their app shell to mean "fill the
        // window", and all three were dropped. Engram's composition root
        // measured 1280x776 in a 1280x900 window, with rows 776..899 at
        // alpha 0 -- unpainted, not painted in another colour.
        let out = min_height_chain("100vh");
        assert!(out.contains(".fillMaxHeight()"), "got:\n{out}");
        assert!(!out.contains(".heightIn("), "got:\n{out}");
    }

    #[test]
    fn a_numeric_min_height_is_a_floor_not_a_size() {
        // `heightIn(min = ..)` rather than `height(..)`: a floor composes with
        // an authored height instead of replacing it.
        let out = min_height_chain("60");
        assert!(out.contains(".heightIn(min = 60.dp)"), "got:\n{out}");
        assert!(!out.contains(".height(60.dp)"), "got:\n{out}");
    }

    #[test]
    fn a_zero_min_height_constrains_nothing_and_emits_nothing() {
        let out = min_height_chain("0");
        assert!(!out.contains(".heightIn("), "got:\n{out}");
        assert!(!out.contains(".fillMaxHeight()"), "got:\n{out}");
    }

    #[test]
    fn min_height_composes_with_an_authored_height() {
        let m = component("F", vec![], vec![]);
        let mut n = node("Box", vec![], vec![node("Text", vec![], vec![])]);
        n.part_name = Some("b".to_string());
        let l = layout("F", n);
        let mut sheet = empty_style("F");
        sheet.parts.push(part(
            "b",
            vec![sprop("height", "40"), sprop("min-height", "60")],
            vec![],
        ));
        let out = from_pipeline(&m, &l, &sheet).expect("emit ok").output;
        assert!(out.contains(".height(40.dp)"), "got:\n{out}");
        assert!(out.contains(".heightIn(min = 60.dp)"), "got:\n{out}");
    }

    #[test]
    fn min_height_modifiers_carry_their_imports() {
        // Emitting a modifier without its import is Kotlin that does not
        // compile -- the same shape as the XAML `Not()` helper in #14793, and
        // why #14798 pins `fillMaxSize`'s import too. Asserted on a component
        // that authors NEITHER, because the import block is unconditional.
        let out = min_height_chain("60");
        assert!(
            out.contains("import androidx.compose.foundation.layout.fillMaxHeight"),
            "got:\n{out}"
        );
        assert!(
            out.contains("import androidx.compose.foundation.layout.heightIn"),
            "got:\n{out}"
        );
    }

    #[test]
    fn a_consumed_min_height_is_not_also_reported_as_dropped() {
        // The reporter and the lowering must ask the SAME question (#14810).
        // Before this, `min-height` appeared 4 times in TaskApp's drop report
        // while reaching nothing; reporting it as dropped once it IS lowered
        // would be the opposite error, and a report that cries wolf stops
        // being read.
        let m = component("F", vec![], vec![]);
        let mut n = node("Box", vec![], vec![node("Text", vec![], vec![])]);
        n.part_name = Some("b".to_string());
        let l = layout("F", n);
        let mut sheet = empty_style("F");
        sheet.parts.push(part("b", vec![sprop("min-height", "100vh")], vec![]));
        let _ = from_pipeline(&m, &l, &sheet).expect("emit ok");
        let drops = dropped_style_properties(&sheet);
        let names: Vec<&str> = drops.iter().map(|d| d.name.as_str()).collect();
        assert!(!names.contains(&"min-height"), "got: {names:?}");
    }

    /// A `Stack` layers its children on top of one another and has no
    /// arrangement at all, so a gap there is meaningless rather than merely
    /// unsupported. Dropped deliberately instead of guessed at.
    ///
    /// This assertion used to name `Box`. UI60 (#14828) moved the stacking
    /// meaning to `Stack`, where UI29 always had it -- so the claim is
    /// unchanged and the primitive it is made about is the corrected one.
    #[test]
    fn gap_on_a_stack_emits_no_arrangement() {
        let m = component("F", vec![], vec![]);
        let mut n = node("Stack", vec![], vec![node("Text", vec![], vec![])]);
        n.part_name = Some("b".to_string());
        let l = layout("F", n);
        let mut sheet = empty_style("F");
        sheet.parts.push(part("b", vec![sprop("gap", "8px")], vec![]));

        let out = from_pipeline(&m, &l, &sheet).expect("emit ok").output;
        assert!(!out.contains("Arrangement.spacedBy"), "got:\n{out}");
    }

    /// The other half of the same change: a `Box` IS a flow container after
    /// UI60, so a gap on one is now real spacing rather than a discard.
    ///
    /// Worth pinning separately because it is a behaviour change nobody
    /// asked for -- `gap` on a Box was silently dropped before and now
    /// spaces the children apart. A package that authored one expecting
    /// nothing to happen will move.
    #[test]
    fn gap_on_a_box_now_arranges_because_a_box_is_flow() {
        let m = component("F", vec![], vec![]);
        let mut n = node(
            "Box",
            vec![],
            vec![node("Text", vec![], vec![]), node("Text", vec![], vec![])],
        );
        n.part_name = Some("b".to_string());
        let l = layout("F", n);
        let mut sheet = empty_style("F");
        sheet.parts.push(part("b", vec![sprop("gap", "8px")], vec![]));

        let out = from_pipeline(&m, &l, &sheet).expect("emit ok").output;
        assert!(
            out.contains("verticalArrangement = Arrangement.spacedBy(8.dp)"),
            "got:\n{out}"
        );
    }

    /// #14810 — before this, Compose reported nothing, so an empty
    /// `styleDegradations` meant "nobody looked" rather than "nothing was
    /// lost". TaskApp drops 43 distinct properties, including 318
    /// `border-radius` and 48 `font-weight`, while the strict
    /// `native-complete` profile passed.
    #[test]
    fn dropped_properties_are_reported_with_a_reason() {
        let mut sheet = empty_style("F");
        // `box-shadow` has no Compose lowering at all. This fixture used to
        // name `border-radius` and then `letter-spacing`; both are now native,
        // so keeping them here would turn progress into a failing test.
        sheet.parts.push(part(
            "card",
            vec![
                sprop("box-shadow", "0 1px 2px #000"),
                sprop("background", "#ff0000"),
                sprop("letter-spacing", "0.07em"),
            ],
            vec![],
        ));

        let drops = dropped_style_properties(&sheet);
        let names: Vec<&str> = drops.iter().map(|d| d.name.as_str()).collect();

        assert!(names.contains(&"box-shadow"), "got: {names:?}");
        assert!(!names.contains(&"letter-spacing"), "got: {names:?}");
        // `background` IS lowered, so it must not appear -- a reporter that
        // named everything would be as useless as one that named nothing.
        assert!(!names.contains(&"background"), "got: {names:?}");

        let shadow = drops.iter().find(|d| d.name == "box-shadow").unwrap();
        assert_eq!(shadow.part, "card");
        assert_eq!(shadow.value, "0 1px 2px #000");
        assert!(
            shadow.reason.contains("Modifier.shadow"),
            "the reason must be actionable, got: {}",
            shadow.reason
        );
    }


    /// #14810 — a property consumed OUTSIDE the style match must not be
    /// reported as dropped.
    ///
    /// `elevation` is read by `part_elevation_tier` straight from the base
    /// props, so it never reaches the match's `_` arm as "handled" — and the
    /// reporter counted all 16 of TaskApp's as drops while the emitter was
    /// happily producing 16 `.shadow(..)` calls. A drop report that cries wolf
    /// is worse than no report, because the real entries stop being read.
    #[test]
    fn properties_handled_by_elevation_are_not_reported_as_dropped() {
        let mut sheet = empty_style("F");
        sheet.parts.push(part(
            "card",
            vec![sprop("elevation", "raised"), sprop("box-shadow", "0 1px 2px #000")],
            vec![],
        ));

        let names: Vec<String> = dropped_style_properties(&sheet)
            .into_iter()
            .map(|d| d.name)
            .collect();

        assert!(
            !names.iter().any(|n| n == "elevation"),
            "`elevation: raised` IS lowered, via part_elevation_tier — got: {names:?}"
        );
        assert!(
            !names.iter().any(|n| n == "box-shadow"),
            "the non-inset CSS companion is represented by native elevation — got: {names:?}"
        );
    }

    /// The other half: an `elevation` value the lowering does NOT recognise is
    /// a real drop, and must be reported. Both directions matter — the fix for
    /// the false positive must not blanket-silence the property.
    #[test]
    fn an_unrecognised_elevation_value_is_still_reported() {
        let mut sheet = empty_style("F");
        sheet
            .parts
            .push(part("card", vec![sprop("elevation", "floaty")], vec![]));

        let names: Vec<String> = dropped_style_properties(&sheet)
            .into_iter()
            .map(|d| d.name)
            .collect();
        assert!(
            names.iter().any(|n| n == "elevation"),
            "`elevation: floaty` is not a tier and IS discarded — got: {names:?}"
        );
    }


    /// #14810 — the same false-positive class as `elevation`, found by
    /// following the first one: `flex-grow` is consumed by
    /// `compose_row_weight`, not by the style match, so every usable value was
    /// reported as dropped — 6 against 6 `.weight(..)` calls emitted.
    #[test]
    fn a_usable_flex_grow_is_not_reported_as_dropped() {
        let mut sheet = empty_style("F");
        sheet
            .parts
            .push(part("row-child", vec![sprop("flex-grow", "1")], vec![]));
        let names: Vec<String> = dropped_style_properties(&sheet)
            .into_iter()
            .map(|d| d.name)
            .collect();
        assert!(!names.iter().any(|n| n == "flex-grow"), "got: {names:?}");
    }

    /// And the other direction: a value the lowering cannot use stays
    /// intrinsic, so it really is discarded and must be reported.
    #[test]
    fn an_unusable_flex_grow_is_still_reported() {
        for bad in ["0", "-1", "wide"] {
            let mut sheet = empty_style("F");
            sheet
                .parts
                .push(part("row-child", vec![sprop("flex-grow", bad)], vec![]));
            let names: Vec<String> = dropped_style_properties(&sheet)
                .into_iter()
                .map(|d| d.name)
                .collect();
            assert!(
                names.iter().any(|n| n == "flex-grow"),
                "`flex-grow: {bad}` stays intrinsic and IS discarded — got: {names:?}"
            );
        }
    }

}

// =====================================================================
// #15141 -- an unresolvable colour is dropped, never painted invisible
// =====================================================================
#[cfg(test)]
mod colour_keyword_tests {
    use super::*;
    use mosstyle_compiler::PartStyle;

    /// The CSS-wide keywords are cascade instructions, not colours. They
    /// used to reach `_ => Color.Transparent`, which is how
    /// `color: inherit` on an inline editor produced
    /// `TextStyle(color = Color.Transparent)` -- text that renders
    /// perfectly and is invisible.
    #[test]
    fn a_css_wide_keyword_is_dropped() {
        for keyword in ["inherit", "initial", "unset", "revert"] {
            assert_eq!(
                compose_color_value(keyword),
                None,
                "`{keyword}` must be dropped, not painted"
            );
        }
    }

    /// The same trap swallowed every colour name Compose has no case for.
    /// A typo or a design-token name became invisible rather than
    /// obviously-unstyled.
    #[test]
    fn an_unresolvable_colour_name_is_dropped() {
        assert_eq!(compose_color_value("rebeccapurple"), None);
        assert_eq!(compose_color_value("--brand-accent"), None);
        assert_eq!(compose_color_value("#gggggg"), None);
        assert_eq!(compose_color_value(""), None);
    }

    /// `transparent` is an AUTHORED answer, not a fallback: someone asking
    /// for nothing painted must still get nothing painted. If this ever
    /// starts returning `None` the distinction has been lost.
    #[test]
    fn transparent_is_still_a_real_answer() {
        assert_eq!(
            compose_color_value("transparent").as_deref(),
            Some("Color.Transparent")
        );
        assert_eq!(
            compose_color_value("clear").as_deref(),
            Some("Color.Transparent")
        );
    }

    /// SECURITY. `px_or_none` is the only guard between an authored
    /// length and an UNQUOTED position in generated Kotlin
    /// (`fontSize = {sz}.sp`). `.msl` admits a quoted STRING that arrives
    /// here verbatim, so a hostile length is arbitrary Kotlin tokens
    /// inside an argument list -- the same class as the `#00)+E(/*`
    /// escape previously fixed in the Dart emitter.
    ///
    /// This guard used to be nested inside `compose_box_style`, leaving
    /// `sheet_text_style` -- the one other place lowering `font-size` --
    /// reaching that sink through `strip_css_px`, which validates
    /// nothing. There is one definition now, and this pins it.
    #[test]
    fn a_hostile_length_never_reaches_generated_kotlin() {
        for hostile in [
            "0.sp, color = Color.Red); mosaicPwn(",
            "12) /* ",
            "1;System.exit(0)",
            "$-{}",
            "16px\n, foo = 1",
        ] {
            assert_eq!(
                px_or_none(hostile),
                None,
                "`{hostile}` must not reach an unquoted Kotlin position"
            );
        }
        // ordinary lengths still pass, with or without the unit
        assert_eq!(px_or_none("13px").as_deref(), Some("13"));
        assert_eq!(px_or_none("6.5px").as_deref(), Some("6.5"));
        assert_eq!(px_or_none("0").as_deref(), Some("0"));
        assert_eq!(px_or_none("-2px").as_deref(), Some("-2"));
        assert_eq!(px_or_none(""), None);
    }

    /// The guard must be at the SINK, not merely available nearby. An
    /// earlier version of this test only exercised `px_or_none` directly,
    /// so reverting `sheet_text_style`'s arm to the unguarded
    /// `strip_css_px` broke nothing and the test still passed. This one
    /// drives the actual lowering and inspects what would be written into
    /// the generated Kotlin.
    #[test]
    fn a_hostile_sheet_font_size_does_not_reach_the_emitted_text_args() {
        fn sheet_map(value: &str) -> PartStyleMap {
            build_part_style_map(
                &StyleDef {
                    component_name: "X".to_string(),
                    parts: vec![PartStyle {
                        name: "sheet".to_string(),
                        base: vec![StyleProp {
                            name: "font-size".to_string(),
                            value: value.to_string(),
                        }],
                        transitions: vec![],
                        states: vec![],
                    }],
                },
                &[],
            )
        }

        let hostile = "0.sp, color = Color.Red); mosaicPwn(";
        let ctx = sheet_text_style(&sheet_map(hostile), "sheet");
        assert_eq!(
            ctx.size, None,
            "a hostile font-size must be dropped before it becomes `fontSize = ..sp`"
        );
        let args = ctx.text_args();
        assert!(
            !args.contains("mosaicPwn") && !args.contains("Color.Red"),
            "hostile tokens reached the emitted Kotlin argument list: {args}"
        );
        assert!(
            !args.contains("fontSize"),
            "no fontSize should be emitted at all for a rejected value: {args}"
        );

        // and a legitimate size still lowers
        assert_eq!(
            sheet_text_style(&sheet_map("13px"), "sheet").size.as_deref(),
            Some("13")
        );
    }

    /// Everything that resolved before still resolves identically.
    #[test]
    fn resolvable_colours_are_unchanged() {
        assert_eq!(
            compose_color_value("#1e1e1e").as_deref(),
            Some("Color(0xFF1E1E1E)")
        );
        assert_eq!(compose_color_value("#fff").as_deref(), Some("Color(0xFFFFFFFF)"));
        assert_eq!(compose_color_value("white").as_deref(), Some("Color.White"));
        assert_eq!(compose_color_value("grey").as_deref(), Some("Color.Gray"));
    }
}

/// UI48 §7.5 (ENV2): a layout variant compiles beside the default.
#[cfg(test)]
mod layout_variant_tests {
    use super::*;

    /// The names a platform half defines, as `internal fun name(`.
    fn platform_functions(source: &str) -> Vec<&str> {
        source
            .lines()
            .filter_map(|line| line.strip_prefix("internal fun "))
            .filter_map(|rest| rest.split('(').next())
            .collect()
    }

    #[test]
    fn both_platform_halves_define_the_functions_components_call() {
        // Every seam a component calls exists on both platforms, so the
        // shared component source compiles on each (UI89 §3.4).
        let desktop = platform_functions(DESKTOP_PLATFORM_KT);
        let android = platform_functions(ANDROID_PLATFORM_KT);
        assert_eq!(
            desktop,
            ["mosaicDragText", "mosaicDragPosition", "mosaicDragTransfer", "mosaicDragEnded"]
        );
        // Android has one function more, which only its activity calls: the
        // window-wide target that ends a drag no component wanted (UI89 §3.5).
        assert_eq!(&android[..4], desktop.as_slice());
        assert_eq!(&android[4..], ["MosaicDragEndWatcher"]);
        assert!(ANDROID_PLATFORM_KT
            .contains("override fun onDrop(event: DragAndDropEvent): Boolean = false"));
        assert!(ANDROID_PLATFORM_KT
            .contains("override fun onEnded(event: DragAndDropEvent) = mosaicDragEnded(event)"));
        assert!(ANDROID_PLATFORM_KT.contains("propagateMinConstraints = true,"));
        assert!(ANDROID_PLATFORM_KT.contains("localState is MosaicDrag"));
        // A target's drag end reaches the platform half.
        let drag = emit_drag_helpers();
        assert!(drag.contains("override fun onEnded(event: DragAndDropEvent) {\n                data = null\n                mosaicDragEnded(event)\n"));
        // Android keeps AWT out, and carries the text where every event can
        // read it -- clipData arrives only with the drop.
        assert!(!ANDROID_PLATFORM_KT.contains("java.awt"));
        assert!(ANDROID_PLATFORM_KT.contains("localState = MosaicDrag(text, onCompleted)"));
        assert!(ANDROID_PLATFORM_KT.contains("compareAndSet(false, true)"));
    }

    #[test]
    fn variant_composable_names_are_pascal_case_and_refuse_unusable_names() {
        assert_eq!(variant_composable_name("EngramApp", "touch").as_deref(), Some("EngramAppTouch"));
        assert_eq!(variant_composable_name("Card", "task-list").as_deref(), Some("CardTaskList"));
        assert_eq!(variant_composable_name("Card", "big_screen").as_deref(), Some("CardBigScreen"));
        for bad in ["", "-", "a--b", "a b", "a.b", "é"] {
            assert_eq!(variant_composable_name("Card", bad), None, "{bad:?}");
        }
    }

    fn compile(mil: &str, mll: &str) -> (MosmodelComponent, LayoutDef, StyleDef) {
        let model = mosmodel_compiler::compile(mil).expect("mil");
        let layout = moslayout_compiler::compile(mll, Some(&model.descriptor_json)).expect("mll");
        let style = mosstyle_compiler::compile("style Card { }", Some(&layout.part_map_json))
            .expect("msl")
            .def;
        (model.component, layout.def, style)
    }

    #[test]
    fn a_variant_names_its_own_composable_and_reuses_the_default_interface() {
        let (model, layout, style) = compile(
            "component Card { slot label : text ; emit onTap ; }",
            "layout Card { Text [ root ] ( content : slot: label ) }",
        );
        let default = from_pipeline(&model, &layout, &style).unwrap().output;
        let variant = from_pipeline_variant(&model, &layout, &style, "touch").unwrap().output;
        assert!(default.contains("sealed class CardEvent"), "{default}");
        assert!(default.contains("\nfun Card(\n"), "{default}");
        assert!(!variant.contains("sealed class CardEvent"), "{variant}");
        assert!(variant.contains("\nfun CardTouch(\n"), "{variant}");
        assert!(!variant.contains("\nfun Card(\n"), "{variant}");
        assert!(variant.contains("dispatch: (CardEvent) -> Unit"), "{variant}");
    }

    #[test]
    fn a_variant_with_grouped_props_declares_no_props_classes() {
        // Enough slots that the signature takes one props object.
        let slots: String = (0..300).map(|i| format!("slot s{i} : text ; ")).collect();
        let (model, layout, style) = compile(
            &format!("component Card {{ {slots} }}"),
            "layout Card { Text [ root ] ( content : slot: s0 ) }",
        );
        assert!(needs_props_object(&model.slots));
        let default = from_pipeline(&model, &layout, &style).unwrap().output;
        let variant = from_pipeline_variant(&model, &layout, &style, "touch").unwrap().output;
        assert!(default.contains("data class CardProps("), "default declares the props");
        assert!(default.contains("import androidx.compose.runtime.Immutable"));
        assert!(!variant.contains("data class CardProps"), "variant reuses them");
        assert!(!variant.contains("import androidx.compose.runtime.Immutable"));
        assert!(variant.contains("props: CardProps,"));
    }

    #[test]
    fn an_unusable_variant_name_is_an_error() {
        let (model, layout, style) = compile(
            "component Card { slot label : text ; }",
            "layout Card { Text [ root ] ( content : slot: label ) }",
        );
        assert!(from_pipeline_variant(&model, &layout, &style, "a b").is_err());
    }
}

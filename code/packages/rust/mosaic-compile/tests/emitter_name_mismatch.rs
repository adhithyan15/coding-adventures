//! UI23 §6 rule L2 at the emitter boundary (#23592): **every** backend refuses a
//! layout whose component name is not the interface's.
//!
//! An emitter is handed three separately compiled files: `Card.mil` (the
//! interface), a `.mll` (the layout) and a `.msl` (the style). If the layout
//! says `Other`, then somebody misspelt or copy-pasted a name, and the only
//! honest answer is to stop:
//!
//! ```text
//!   Card.mil      Card.mll          emitter
//!   component  +  layout Card   ->  Ok
//!   component  +  layout Other  ->  Err("component name mismatch: ...")
//! ```
//!
//! One emitter (Compose) used to return `Ok` here, which is why this is a table
//! over all of them rather than one test per crate: an emitter that drops the
//! check, or a new one that never had it, fails here. It lives in
//! `mosaic-compile` because this crate already depends on every emitter, so the
//! build tool runs it whenever any of them changes.
//!
//! Everything is in memory: no file, process or clock is touched.

use std::collections::{BTreeSet, HashMap};

use mosaic_package_artifact_builder::{compose_component_with_model, ComposedComponent};

/// The whole refusal, for the ordinary misspelt-name case.
const EXPECTED: &str = "component name mismatch: mosmodel says 'Card', moslayout says 'Other'";

/// The longest a refusal may be, however long the names are.
const MESSAGE_BUDGET: usize = 2_000;

/// What an emitter did: `Ok`, or the error as `Display` and as `Debug`.
type Outcome = Result<(), (String, String)>;

/// One public way into a backend that pairs an interface with a layout.
type Entry = fn(&ComposedComponent) -> Outcome;

/// Keep only the refusal, which is all this test looks at.
fn outcome<T, E: std::fmt::Display + std::fmt::Debug>(result: Result<T, E>) -> Outcome {
    result
        .map(drop)
        .map_err(|error| (error.to_string(), format!("{error:?}")))
}

macro_rules! entry {
    ($name:literal, $call:expr) => {{
        // The table writes every entry point as a closure, so that the rows
        // with extra arguments and the rows without them read alike.
        #[allow(clippy::redundant_closure, clippy::redundant_closure_call)]
        fn run(c: &ComposedComponent) -> Outcome {
            outcome(($call)(&c.model.component, &c.layout.def, &c.style))
        }
        ($name, run as Entry)
    }};
}

/// The one list of emitter crates and their entry points.
fn emitters() -> Vec<(&'static str, Vec<(&'static str, Entry)>)> {
    use mosaic_emit_compose::pipeline as compose;
    use mosaic_emit_flutter::pipeline as flutter;
    use mosaic_emit_html::pipeline as html;
    use mosaic_emit_paint as paint;
    use mosaic_emit_qt::pipeline as qt;
    use mosaic_emit_react::pipeline as react;
    use mosaic_emit_swiftui::pipeline as swiftui;
    use mosaic_emit_webcomponent::pipeline as webcomponent;
    use mosaic_emit_xaml as xaml;

    vec![
        (
            "mosaic-emit-compose",
            vec![
                entry!("from_pipeline", |i, l, s| compose::from_pipeline(i, l, s)),
                entry!("from_pipeline_variant", |i, l, s| {
                    compose::from_pipeline_variant(i, l, s, "touch")
                }),
            ],
        ),
        (
            "mosaic-emit-flutter",
            vec![
                entry!("from_pipeline", |i, l, s| flutter::from_pipeline(i, l, s)),
                entry!("from_pipeline_variant", |i, l, s| {
                    flutter::from_pipeline_variant(i, l, s, "touch")
                }),
                entry!("from_pipeline_with_options", |i, l, s| {
                    flutter::from_pipeline_with_options(i, l, s, &Default::default())
                }),
            ],
        ),
        (
            "mosaic-emit-html",
            vec![
                entry!("from_pipeline", |i, l, s| html::from_pipeline(i, l, s)),
                entry!("from_pipeline_with_slot_values", |i, l, s| {
                    html::from_pipeline_with_slot_values(i, l, s, &HashMap::new())
                }),
                entry!("from_pipeline_with_sample_slot_values", |i, l, s| {
                    html::from_pipeline_with_sample_slot_values(i, l, s)
                }),
                entry!("from_pipeline_with_options", |i, l, s| {
                    html::from_pipeline_with_options(i, l, s, &Default::default())
                }),
            ],
        ),
        (
            "mosaic-emit-paint",
            vec![
                entry!("render_scene_from_pipeline", |i, l, s| {
                    paint::render_scene_from_pipeline(i, l, s, 100.0, 100.0)
                }),
                entry!("render_scene_from_pipeline_with_slot_values", |i, l, s| {
                    paint::render_scene_from_pipeline_with_slot_values(
                        i,
                        l,
                        s,
                        &HashMap::new(),
                        100.0,
                        100.0,
                    )
                }),
                entry!(
                    "render_scene_from_pipeline_with_sample_slot_values",
                    |i, l, s| {
                        paint::render_scene_from_pipeline_with_sample_slot_values(
                            i, l, s, 100.0, 100.0,
                        )
                    }
                ),
                entry!("render_png_from_pipeline_with_slot_values", |i, l, s| {
                    paint::render_png_from_pipeline_with_slot_values(
                        i,
                        l,
                        s,
                        &HashMap::new(),
                        100.0,
                        100.0,
                    )
                }),
            ],
        ),
        (
            "mosaic-emit-qt",
            vec![
                entry!("from_pipeline", |i, l, s| qt::from_pipeline(i, l, s)),
                entry!("from_pipeline_variant", |i, l, s| {
                    qt::from_pipeline_variant(i, l, s, "touch")
                }),
                entry!("from_pipeline_variant_with_options", |i, l, s| {
                    qt::from_pipeline_variant_with_options(i, l, s, "touch", &Default::default())
                }),
                entry!("from_pipeline_with_options", |i, l, s| {
                    qt::from_pipeline_with_options(i, l, s, &Default::default())
                }),
            ],
        ),
        (
            "mosaic-emit-react",
            vec![
                entry!("from_pipeline", |i, l, s| react::from_pipeline(i, l, s)),
                entry!("from_pipeline_with_options", |i, l, s| {
                    react::from_pipeline_with_options(i, l, s, &Default::default())
                }),
            ],
        ),
        (
            "mosaic-emit-swiftui",
            vec![
                entry!("from_pipeline", |i, l, s| swiftui::from_pipeline(i, l, s)),
                entry!("from_pipeline_variant", |i, l, s| {
                    swiftui::from_pipeline_variant(i, l, s, "touch")
                }),
                entry!("from_pipeline_with_options", |i, l, s| {
                    swiftui::from_pipeline_with_options(i, l, s, &Default::default())
                }),
            ],
        ),
        (
            "mosaic-emit-webcomponent",
            vec![
                entry!("from_pipeline", |i, l, s| webcomponent::from_pipeline(
                    i, l, s
                )),
                entry!("from_pipeline_with_options", |i, l, s| {
                    webcomponent::from_pipeline_with_options(i, l, s, &Default::default())
                }),
            ],
        ),
        (
            "mosaic-emit-xaml",
            vec![
                entry!("from_pipeline", |i, l, s| {
                    xaml::from_pipeline(i, l, s, None, &Default::default())
                }),
                entry!("from_pipeline_variant", |i, l, s| {
                    xaml::from_pipeline_variant(i, l, s, None, "touch", &Default::default())
                }),
            ],
        ),
    ]
}

/// A valid `Card` triple, then renamed on each side. The names are assigned
/// after compiling so that names no grammar admits (control characters) reach
/// the emitters too, as they could from a hand-built IR.
fn pair(interface: &str, layout: &str) -> ComposedComponent {
    let model = mosmodel_compiler::compile("component Card { }").expect("interface compiles");
    let mut composed = compose_component_with_model(
        "Card",
        model,
        "layout Card { Box { } }",
        "style Card { }",
        &[],
        None,
    )
    .unwrap_or_else(|error| panic!("fixture composes: {error}"));
    composed.model.component.component = interface.to_string();
    composed.layout.def.component_name = layout.to_string();
    composed
}

/// Every entry point that did not refuse in the expected way, as `crate::fn`.
fn offenders(composed: &ComposedComponent, refuses: impl Fn(&str, &str) -> bool) -> Vec<String> {
    let mut found = Vec::new();
    for (crate_name, entries) in emitters() {
        for (entry_name, run) in entries {
            match run(composed) {
                Err((display, debug)) if refuses(&display, &debug) => {}
                Err((display, _)) => found.push(format!(
                    "{crate_name}::{entry_name}: {}",
                    display.chars().take(120).collect::<String>().escape_debug()
                )),
                Ok(()) => found.push(format!("{crate_name}::{entry_name}: Ok")),
            }
        }
    }
    found
}

/// The control: the refusals below are about the name, not a broken fixture.
#[test]
fn every_emitter_accepts_matching_names() {
    let composed = pair("Card", "Card");
    for (crate_name, entries) in emitters() {
        for (entry_name, run) in entries {
            assert_eq!(run(&composed), Ok(()), "{crate_name}::{entry_name}");
        }
    }
}

#[test]
fn every_emitter_refuses_another_components_layout() {
    let found = offenders(&pair("Card", "Other"), |display, debug| {
        // Paint reports errors as `String`, so it has no variant to name.
        display == EXPECTED
            && (debug.starts_with("ComponentNameMismatch") || debug.starts_with('"'))
    });
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn a_near_miss_is_refused_too() {
    for layout in ["card", "Cards", "Car", "", "Card "] {
        let found = offenders(&pair("Card", layout), |display, _| {
            display.starts_with("component name mismatch: ")
        });
        assert!(found.is_empty(), "layout {layout:?}: {found:#?}");
    }
}

/// Fault injection: hostile names on either side. The refusal stays short and
/// on one line, in `Display` and in `Debug`.
#[test]
fn hostile_names_are_echoed_bounded_and_escaped() {
    let long = "A".repeat(100_000);
    let control = "Ot\u{1b}[2J\r\n\0\u{202e}\u{2028}her".to_string();
    let both = "\u{7}".repeat(100_000);
    for hostile in [long.as_str(), control.as_str(), both.as_str()] {
        for (interface, layout) in [("Card", hostile), (hostile, "Card")] {
            let found = offenders(&pair(interface, layout), |display, debug| {
                display.starts_with("component name mismatch: ")
                    && [display, debug].iter().all(|text| {
                        text.len() < MESSAGE_BUDGET
                            && !text
                                .chars()
                                .any(|c| c.is_control() || "\u{202e}\u{2028}".contains(c))
                    })
            });
            assert!(found.is_empty(), "{found:#?}");
        }
    }
}

/// The table above is only as good as its coverage, so it is checked against
/// the crate's own dependency list: a tenth emitter must be added to it.
#[test]
fn the_table_names_every_emitter_this_crate_links() {
    let linked: BTreeSet<&str> = include_str!("../Cargo.toml")
        .lines()
        .filter(|line| line.starts_with("mosaic-emit-"))
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    let listed: BTreeSet<&str> = emitters().iter().map(|(name, _)| *name).collect();
    assert_eq!(listed, linked);
}

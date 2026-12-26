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

/// Names that only look right. Whatever the pair, the two names in the refusal
/// must not read alike: the typo being reported has to be visible.
#[test]
fn different_names_never_read_alike() {
    let long = "A".repeat(200);
    let mut late = long.clone();
    late.replace_range(150..151, "B");
    let pairs = [
        ("Card", "C\u{430}rd"),         // Cyrillic а
        ("Card", "Card\u{3164}"),       // Hangul filler
        ("\u{115f}", "\u{1160}"),       // two more fillers, and nothing else
        ("Card", "Card\u{2800}"),       // blank braille
        ("A\u{2026}", "A..."),          // a literal ellipsis
        (long.as_str(), late.as_str()), // differing only past the cut
    ];
    for (interface, layout) in pairs {
        let found = offenders(&pair(interface, layout), |display, _| {
            display
                .strip_prefix("component name mismatch: mosmodel says '")
                .and_then(|rest| rest.strip_suffix('\''))
                .and_then(|rest| rest.split_once("', moslayout says '"))
                .is_some_and(|(ours, theirs)| {
                    ours != theirs
                        && display
                            .chars()
                            .all(|c| c == '…' || c == ' ' || c.is_ascii_graphic())
                })
        });
        assert!(found.is_empty(), "{interface:?} / {layout:?}: {found:#?}");
    }
}

// ===========================================================================
// Is the table complete?
//
// The tests above are only as good as the table's coverage, so it is checked
// two ways, both from source text compiled into this test:
//
//   * crates: every `mosaic-emit-*` crate this crate's manifest mentions, in
//     any form (plain, indented, renamed with `package =`, or a table header),
//     must have a row;
//   * entry points: in each of those crates' sources, every `pub fn` whose
//     signature takes both a `MosmodelComponent` and a `LayoutDef` must be in
//     that row, apart from the report-only functions in `NOT_EMITTERS`.
//
// What this does *not* see: a function reached only through a `pub use` of a
// differently named item, one that takes the two IRs under a type alias or
// wrapped in another struct, or one generated by a macro. A new source module
// is caught (`SOURCES` must list it); a new emitter crate that `mosaic-compile`
// never links is not.
// ===========================================================================

/// Each emitter crate's source files.
const SOURCES: &[(&str, &[(&str, &str)])] = &[
    (
        "mosaic-emit-compose",
        &[
            ("lib", include_str!("../../mosaic-emit-compose/src/lib.rs")),
            (
                "pipeline",
                include_str!("../../mosaic-emit-compose/src/pipeline.rs"),
            ),
        ],
    ),
    (
        "mosaic-emit-flutter",
        &[
            ("lib", include_str!("../../mosaic-emit-flutter/src/lib.rs")),
            (
                "pipeline",
                include_str!("../../mosaic-emit-flutter/src/pipeline.rs"),
            ),
        ],
    ),
    (
        "mosaic-emit-html",
        &[
            ("lib", include_str!("../../mosaic-emit-html/src/lib.rs")),
            (
                "pipeline",
                include_str!("../../mosaic-emit-html/src/pipeline.rs"),
            ),
        ],
    ),
    (
        "mosaic-emit-paint",
        &[("lib", include_str!("../../mosaic-emit-paint/src/lib.rs"))],
    ),
    (
        "mosaic-emit-qt",
        &[
            ("lib", include_str!("../../mosaic-emit-qt/src/lib.rs")),
            (
                "pipeline",
                include_str!("../../mosaic-emit-qt/src/pipeline.rs"),
            ),
        ],
    ),
    (
        "mosaic-emit-react",
        &[
            ("lib", include_str!("../../mosaic-emit-react/src/lib.rs")),
            (
                "pipeline",
                include_str!("../../mosaic-emit-react/src/pipeline.rs"),
            ),
        ],
    ),
    (
        "mosaic-emit-swiftui",
        &[
            ("lib", include_str!("../../mosaic-emit-swiftui/src/lib.rs")),
            (
                "pipeline",
                include_str!("../../mosaic-emit-swiftui/src/pipeline.rs"),
            ),
        ],
    ),
    (
        "mosaic-emit-webcomponent",
        &[
            (
                "lib",
                include_str!("../../mosaic-emit-webcomponent/src/lib.rs"),
            ),
            (
                "pipeline",
                include_str!("../../mosaic-emit-webcomponent/src/pipeline.rs"),
            ),
        ],
    ),
    (
        "mosaic-emit-xaml",
        &[
            ("lib", include_str!("../../mosaic-emit-xaml/src/lib.rs")),
            (
                "pipeline",
                include_str!("../../mosaic-emit-xaml/src/pipeline.rs"),
            ),
        ],
    ),
];

/// Public functions that take both IRs but emit nothing from the pair: they
/// report which style properties a backend would drop.
const NOT_EMITTERS: &[&str] = &["dropped_style_properties"];

/// The emitter crates a manifest mentions, however the line is written.
fn emitter_crates(manifest: &str) -> BTreeSet<String> {
    manifest
        .lines()
        .map(|line| line.split('#').next().unwrap_or_default())
        .flat_map(|line| line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')))
        .filter(|word| word.starts_with("mosaic-emit-"))
        .map(str::to_string)
        .collect()
}

/// The `pub fn`s in `source` whose signature names both IR types. The
/// signature is everything from `pub fn` to the body's `{`.
fn paired_entry_points(source: &str) -> BTreeSet<String> {
    source
        .match_indices("pub fn ")
        // Only a declaration: `pub fn` starting its line, so not one quoted in
        // a comment or a string.
        .filter(|(at, _)| {
            let before = &source[..*at];
            before[before.rfind('\n').map_or(0, |n| n + 1)..]
                .trim()
                .is_empty()
        })
        .filter_map(|(at, keyword)| {
            let rest = &source[at + keyword.len()..];
            let signature = &rest[..rest.find('{')?];
            let name = signature.split(['(', '<']).next()?.trim();
            (signature.contains("MosmodelComponent") && signature.contains("LayoutDef"))
                .then(|| name.to_string())
        })
        .collect()
}

#[test]
fn the_table_names_every_emitter_this_crate_links() {
    let linked = emitter_crates(include_str!("../Cargo.toml"));
    let listed: BTreeSet<String> = emitters()
        .iter()
        .map(|(name, _)| name.to_string())
        .collect();
    assert_eq!(listed, linked);
}

#[test]
fn the_table_names_every_public_entry_point() {
    let rows = emitters();
    let scanned: Vec<&str> = SOURCES.iter().map(|(name, _)| *name).collect();
    let tabled: Vec<&str> = rows.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        scanned, tabled,
        "SOURCES and the table list the same crates"
    );

    for ((crate_name, files), (_, entries)) in SOURCES.iter().zip(&rows) {
        // A module that is not listed here would go unread.
        for line in files.iter().flat_map(|(_, source)| source.lines()) {
            let declared = line
                .strip_prefix("pub mod ")
                .or_else(|| line.strip_prefix("mod "))
                .and_then(|rest| rest.strip_suffix(';'));
            if let Some(module) = declared {
                assert!(
                    files.iter().any(|(listed, _)| *listed == module),
                    "{crate_name}: add module {module} to SOURCES"
                );
            }
        }
        let public: BTreeSet<String> = files
            .iter()
            .flat_map(|(_, source)| paired_entry_points(source))
            .filter(|name| !NOT_EMITTERS.contains(&name.as_str()))
            .collect();
        let listed: BTreeSet<String> = entries.iter().map(|(name, _)| name.to_string()).collect();
        assert_eq!(public, listed, "{crate_name}");
    }
}

/// The scanners are themselves checked, on text written to trip them.
#[test]
fn the_source_scanners_see_every_form() {
    let manifest = "\
  mosaic-emit-a = { path = \"../mosaic-emit-a\" }
renamed = { package = \"mosaic-emit-b\", path = \"x\" }
[dependencies.mosaic-emit-c]
# mosaic-emit-commented = \"1\"
";
    let crates: Vec<String> = emitter_crates(manifest).into_iter().collect();
    assert_eq!(crates, ["mosaic-emit-a", "mosaic-emit-b", "mosaic-emit-c"]);

    let source = "\
pub fn one(i: &MosmodelComponent, l: &LayoutDef) -> u8 {
    0
}
    pub fn two<T>(
        i: &mosmodel_compiler::MosmodelComponent,
        l: &LayoutDef,
    ) -> T {
pub fn only_layout(l: &LayoutDef) {}
fn private(i: &MosmodelComponent, l: &LayoutDef) {}
pub(crate) fn internal(i: &MosmodelComponent, l: &LayoutDef) {}
/// pub fn quoted(i: &MosmodelComponent, l: &LayoutDef) {}
";
    let names: Vec<String> = paired_entry_points(source).into_iter().collect();
    assert_eq!(names, ["one", "two"]);
}

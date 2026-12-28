//! `Text` and `Heading` through the recording kit (UI97 brick 4).
//!
//! The property that matters: **the accessible name equals the drawn text**.

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};

use coding_adventures_test_bootstrap::pbt::{check_property, gen_bytes_slice, PbtOptions};
use coding_adventures_test_bootstrap::Verdict;
use common::*;
use mosaic_a11y_check::{check, lines};
use mosaic_host_vectors::parse::parse;
use mosaic_host_vectors::run::{run, Drivers, RunLimits, Status};
use mosaic_host_vectors::schema::{Profile, Vector};
use mosaic_kit::{
    authored_shown, name_slot, shown_from_host, Column, Group, Heading, HeadingLevel, Kit, Origin,
    Row, ShownText, Text,
};
use mosaic_kit_fake::{
    AgentDriver, InputDriver, Key, KitError, Mounted, RecordedNode, RecordingKit,
};
use mosaic_semantics::{Limits, Provenance, TextClasses, TreeError, ViewText};

fn bound(raw: &str) -> Option<ShownText> {
    shown_from_host(name_slot!("content"), raw, Origin::User).ok()
}

/// A text, a heading and a button, to see them side by side.
fn page<K: Kit>(kit: &K, content: ShownText, level: HeadingLevel) -> Vec<K::Node> {
    vec![
        kit.heading(Heading {
            content: content.clone(),
            level,
        }),
        kit.text(Text { content }),
    ]
}

#[test]
fn the_nodes_are_recorded_and_read_in_order() {
    let mut nodes = page(&RecordingKit, authored_shown!("Total"), HeadingLevel::Two);
    assert!(matches!(nodes[0], RecordedNode::Heading(_)));
    assert!(matches!(nodes[1], RecordedNode::Text(_)));
    nodes.push(save(false));
    let ui = mount(nodes, &Sink::default());
    assert_eq!(
        lines(ui.tree()),
        ["Total, heading, level 2", "Total", "Save, button"]
    );
    assert_eq!(ui.items().len(), 3);
    assert_eq!(ui.buttons(), &ui.items()[2..]);
    assert_eq!(ui.drawn_text(ui.items()[0]), Some("Total"));
    assert_eq!(ui.drawn_text(ui.items()[2]), None);
    // Only the button is a tab stop, and the screen is clean.
    assert_eq!(ui.focus_order(), ui.buttons());
    assert!(check(ui.tree(), &ui.focus_order()).is_empty());
}

#[test]
fn provenance_reaches_the_tree_and_the_agent() {
    let ui = mount(
        vec![
            RecordingKit.text(Text {
                content: authored_shown!("Authored"),
            }),
            RecordingKit.text(Text {
                content: bound("Typed").unwrap(),
            }),
        ],
        &Sink::default(),
    );
    let provenance: Vec<Provenance> = ui
        .items()
        .iter()
        .map(|&id| {
            let name = ui.tree().resolve_name(id).unwrap().unwrap();
            name.provenance()
        })
        .collect();
    assert_eq!(provenance, [Provenance::Authored, Provenance::User]);
    // An agent without the grant reads the developer's words only.
    let view = ui
        .tree()
        .agent_view(ui.items()[1], TextClasses::default())
        .unwrap();
    assert_eq!(
        view.name,
        Some(ViewText::Withheld {
            provenance: Provenance::User
        })
    );
}

#[test]
fn new_content_replaces_the_element_and_keeps_its_level() {
    let sink = Sink::default();
    let mut nodes = page(&RecordingKit, authored_shown!("Ready"), HeadingLevel::Three);
    nodes.push(save(false));
    let mut ui = mount(nodes, &sink);
    let [heading, text, button] = [ui.items()[0], ui.items()[1], ui.items()[2]];
    ui.set_hidden(heading, true).unwrap();
    let again = ui.set_content(heading, bound("Encoded").unwrap()).unwrap();
    assert_ne!(again, heading);
    assert_eq!(ui.drawn_text(heading), None);
    assert_eq!(ui.drawn_text(again), Some("Encoded"));
    assert_eq!(ui.items(), [again, text, button]);
    let node = ui.tree().get(again).unwrap();
    assert_eq!(node.level(), Some(HeadingLevel::Three));
    assert!(node.states().hidden);
    let said = ui.set_content(text, bound("Done").unwrap()).unwrap();
    assert_eq!(ui.tree().get(said).unwrap().level(), None);
    assert_eq!(lines(ui.tree()), ["Done", "Save, button"]);

    assert_eq!(
        ui.set_content(button, bound("No").unwrap()),
        Err(KitError::NotText)
    );
    assert_eq!(
        ui.set_content(heading, bound("No").unwrap()),
        Err(KitError::Tree(TreeError::Stale))
    );
    assert_eq!(ui.press(said), Err(KitError::NotPressable));
    assert_eq!(ui.set_disabled(said, true), Err(KitError::NotPressable));
    assert!(sink.seen.borrow().is_empty());
    ui.key(Key::Tab).unwrap();
    assert_eq!(ui.focused(), Some(button));
    ui.remove(said).unwrap();
    assert_eq!(ui.items(), [again, button]);
    assert_eq!(ui.drawn_text(said), None);
    assert!(!KitError::NotText.to_string().is_empty());
}

/// The fault: the tree's budgets refuse, and nothing changes.
#[test]
fn a_tree_budget_refuses_text_and_leaves_the_screen_as_it_was() {
    let limits = Limits {
        max_text_bytes: 8,
        ..Limits::default()
    };
    let text = |content| RecordingKit.text(Text { content });
    let mount_with = |nodes: Vec<RecordedNode>| {
        Mounted::new(1, limits, nodes, Clock::default(), Sink::default())
    };
    let over = TreeError::TextBudget { limit: 8 };
    assert_eq!(
        mount_with(vec![text(bound("nine char").unwrap())]).err(),
        Some(KitError::Tree(over))
    );
    let mut ui = mount_with(vec![text(bound("four").unwrap())]).unwrap();
    let id = ui.items()[0];
    assert_eq!(
        ui.set_content(id, bound("nine char").unwrap()),
        Err(KitError::Tree(over))
    );
    assert_eq!(ui.drawn_text(id), Some("four"));
    assert_eq!(lines(ui.tree()), ["four"]);

    // An endless source of nodes ends at the node budget.
    let endless = std::iter::repeat_with(|| text(authored_shown!("x")));
    let limits = Limits {
        max_nodes: 16,
        ..Limits::default()
    };
    assert_eq!(
        Mounted::new(1, limits, endless, Clock::default(), Sink::default()).err(),
        Some(KitError::Tree(TreeError::TooManyNodes { limit: 16 }))
    );
}

// ---- name equals drawn text --------------------------------------------------

/// Mount what `kit` makes of `raw` and compare, for every element, what was
/// asked to be drawn (`raw` cleaned), what the screen draws and what it names.
fn named_as_drawn<K: Kit<Node = RecordedNode>>(kit: &K, raw: &str, level: HeadingLevel) -> bool {
    // Refused text puts nothing on screen, so there is nothing to compare.
    let Some(content) = bound(raw) else {
        return true;
    };
    let expected = content.as_str().to_owned();
    let mut ui = mount(page(kit, content, level), &Sink::default());
    let holds = |ui: &Mounted<Clock, Sink>, expected: &str| {
        let said = lines(ui.tree());
        ui.items().len() == 2
            && ui.items().iter().zip(&said).all(|(&id, line)| {
                let name = ui.tree().resolve_name(id).ok().flatten();
                ui.drawn_text(id) == Some(expected)
                    && name.map(|t| t.as_str()) == Some(expected)
                    && line.starts_with(expected)
            })
    };
    if !holds(&ui, &expected) {
        return false;
    }
    // And after the content changes.
    let Some(next) = bound(&format!("{expected} again")) else {
        return true;
    };
    for id in ui.items().to_vec() {
        if ui.set_content(id, next.clone()).is_err() {
            return false;
        }
    }
    holds(&ui, next.as_str())
}

/// Random text from an alphabet heavy in what cleaning and the name rule act
/// on.
fn hostile(program: &[u8]) -> String {
    const PIECES: [&str; 16] = [
        "a",
        "Z",
        "9",
        " ",
        "\n",
        "\t",
        "\u{ad}",
        "\u{200b}",
        "\u{202e}",
        "\u{301}",
        "\u{200d}",
        "\u{5e9}",
        "<",
        ">",
        "\u{1f600}",
        "\u{fe0f}",
    ];
    program
        .iter()
        .map(|&b| PIECES[usize::from(b) % PIECES.len()])
        .collect()
}

fn run_property(holds: impl Fn(&[u8]) -> bool + std::panic::RefUnwindSafe) -> Verdict {
    let options = PbtOptions {
        num_tests: 2000,
        is_ci: true,
        ..PbtOptions::default()
    };
    check_property(
        0x97b4_0001,
        &options,
        |rng| Ok(gen_bytes_slice(rng, 0, 48)),
        |program| holds(program),
        |value, _| (value, 0),
    )
}

fn level_of(program: &[u8]) -> HeadingLevel {
    HeadingLevel::ALL[program.len() % 3]
}

#[test]
fn the_accessible_name_equals_the_drawn_text() {
    let verdict = run_property(|p| named_as_drawn(&RecordingKit, &hostile(p), level_of(p)));
    assert_eq!(verdict, Verdict::Pass);
}

/// The property is not vacuous: most programs make text that is shown.
#[test]
fn the_property_has_something_to_compare() {
    let shown = AtomicUsize::new(0);
    let _ = run_property(|p| {
        shown.fetch_add(usize::from(bound(&hostile(p)).is_some()), Ordering::Relaxed);
        true
    });
    let shown = shown.into_inner();
    assert!(shown > 200, "{shown}");
}

/// The negative control: a kit whose text element says something other than
/// what it was given to draw. The property must fail.
struct Shouting;

impl Kit for Shouting {
    type Node = RecordedNode;

    fn button(&self, button: mosaic_kit::Button) -> RecordedNode {
        RecordingKit.button(button)
    }

    fn text(&self, text: Text) -> RecordedNode {
        let louder = format!("{}!", text.content.as_str());
        RecordingKit.text(Text {
            content: bound(&louder).unwrap_or(text.content),
        })
    }

    fn heading(&self, heading: Heading) -> RecordedNode {
        RecordingKit.heading(heading)
    }

    fn column(&self, column: Column<RecordedNode>) -> RecordedNode {
        RecordingKit.column(column)
    }

    fn row(&self, row: Row<RecordedNode>) -> RecordedNode {
        RecordingKit.row(row)
    }

    fn group(&self, group: Group<RecordedNode>) -> RecordedNode {
        RecordingKit.group(group)
    }
}

#[test]
fn a_kit_that_names_other_than_it_draws_fails_the_property() {
    let verdict = run_property(|p| named_as_drawn(&Shouting, &hostile(p), level_of(p)));
    assert_ne!(verdict, Verdict::Pass);
}

// ---- driven by vectors -------------------------------------------------------

fn drive(component: &str, props: &str, steps: &str, expect: &str) -> Option<Status> {
    let source = format!(
        r#"{{"schema":1,"vector":"text","profiles":["all"],
        "fixture":{{"component":"{component}","props":{props}}},
        "steps":[{steps}],"expect":{expect},"drive":"input",
        "realizable":true,"origin":"profile"}}"#
    );
    input_status(&parse(source.as_bytes()).unwrap())
}

struct Stopped;

impl mosaic_host_vectors::run::Clock for Stopped {
    fn now_millis(&self) -> u64 {
        0
    }
}

fn input_status(vector: &Vector) -> Option<Status> {
    let mut input = InputDriver::new(Clock::default(), Sink::default());
    let drivers = Drivers {
        core: None,
        input: Some(&mut input),
        agent: None,
    };
    let limits = RunLimits::default();
    run(vector, Profile::NativeLinux, drivers, &Stopped, limits).input
}

#[test]
fn a_heading_vector_runs() {
    let expect = r#"{"dispatched":[],"portCalls":[],
        "tree":[{"present":{"role":"heading","name":"Code 39"}}],
        "transcript":["Code 39, heading, level 1"]}"#;
    let status = drive(
        "Heading",
        r#"{"content":" Code 39 ","level":1}"#,
        "",
        expect,
    );
    assert_eq!(status, Some(Status::Pass));
}

#[test]
fn a_text_vector_runs() {
    let expect = r#"{"dispatched":[],"portCalls":[],
        "tree":[{"present":{"role":"text","name":"Ready"}}],
        "transcript":["Ready"]}"#;
    let status = drive("Text", r#"{"content":"Ready"}"#, "", expect);
    assert_eq!(status, Some(Status::Pass));
}

#[test]
fn there_is_nothing_to_press_on_text() {
    let press = r#"{"act":{"role":"text","name":"Ready","action":"invoke"}}"#;
    let expect = r#"{"dispatched":[],"portCalls":[],
        "tree":[{"present":{"role":"text","name":"Ready"}}]}"#;
    let status = drive("Text", r#"{"content":"Ready"}"#, press, expect);
    assert_ne!(status, Some(Status::Pass));
}

#[test]
fn a_misspelt_or_hostile_text_fixture_is_never_mounted() {
    let expect = r#"{"dispatched":[],"portCalls":[],
        "tree":[{"present":{"role":"group"}}]}"#;
    // The control: the same expectation passes for a good fixture.
    assert_eq!(
        drive("Text", r#"{"content":"a"}"#, "", expect),
        Some(Status::Pass)
    );
    for (component, props) in [
        ("Text", r#"{}"#),
        ("Text", r#"{"contents":"a"}"#),
        ("Text", r#"{"content":""}"#),
        ("Text", r#"{"content":"a\u202eb"}"#),
        ("Text", r#"{"content":"a","level":1}"#),
        ("Heading", r#"{"content":"a"}"#),
        ("Heading", r#"{"level":1}"#),
        ("Heading", r#"{"content":"a","level":0}"#),
        ("Heading", r#"{"content":"a","level":4}"#),
        ("Heading", r#"{"content":"a","level":-1}"#),
        ("Heading", r#"{"content":"a","level":1.5}"#),
        ("Heading", r#"{"content":"a","level":257}"#),
        ("Heading", r#"{"content":"a","level":"1"}"#),
        ("Heading", r#"{"content":"a","level":1,"size":2}"#),
    ] {
        let status = drive(component, props, "", expect);
        assert_ne!(status, Some(Status::Pass), "{component} {props}");
    }
}

// ---- through the agent surface ----------------------------------------------

/// Run a `both` vector with both drivers live, and give each one's status.
fn drive_both(source: &str) -> (Option<Status>, Option<Status>) {
    let vector = parse(source.as_bytes()).unwrap();
    let mut input = InputDriver::new(Clock::default(), Sink::default());
    let mut agent = AgentDriver::new(
        Clock::default(),
        AgentSink::default(),
        Still,
        Audit::default(),
    );
    let drivers = Drivers {
        core: None,
        input: Some(&mut input),
        agent: Some(&mut agent),
    };
    let limits = RunLimits::default();
    let report = run(&vector, Profile::NativeLinux, drivers, &Stopped, limits);
    (report.input, report.agent)
}

/// The agent is shown a heading's role and, only with the grant for it, its
/// bound name. Nothing can be done to it.
#[test]
fn a_heading_vector_runs_through_the_agent_surface() {
    let vector = |grant: &str, seen: &str| {
        format!(
            r#"{{"schema":1,"vector":"text","profiles":["all"],
            "fixture":{{"component":"Heading","props":{{"content":"Code 39","level":2}}}},
            "steps":[],{grant}"expect":{{"dispatched":[],"portCalls":[],
            "transcript":["Code 39, heading, level 2"],
            "tree":[{{"present":{{"role":"heading","name":"Code 39"}}}}],
            "snapshot":[{{"role":"group"}},{{"role":"heading",{seen}}}]}},
            "realizable":true,"origin":"profile"}}"#
        )
    };
    let pass = (Some(Status::Pass), Some(Status::Pass));
    let remote = r#""grant":{"text":["remote"]},"#;
    assert_eq!(drive_both(&vector(remote, r#""name":"Code 39""#)), pass);
    assert_eq!(drive_both(&vector("", r#""withheld":true"#)), pass);
    // The control: without the grant the name is not served.
    let (_, agent) = drive_both(&vector("", r#""name":"Code 39""#));
    assert_ne!(agent, Some(Status::Pass));
}

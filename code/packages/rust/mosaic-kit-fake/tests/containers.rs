//! `Column`, `Row` and `Group` through the recording kit (UI97 brick 5).
//!
//! The property that matters: **reading order equals insertion order**.

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};

use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use coding_adventures_test_bootstrap::pbt::{check_property, gen_bytes_slice, PbtOptions};
use coding_adventures_test_bootstrap::Verdict;
use common::*;
use mosaic_a11y_check::{check, lines, Problem};
use mosaic_host_vectors::json::JsonValue;
use mosaic_host_vectors::parse::parse;
use mosaic_host_vectors::run::{run, DriveError, Driver, Drivers, Progress, RunLimits, Status};
use mosaic_host_vectors::schema::{Fixture, Profile, StepOutcome, VectorGrant};
use mosaic_kit::{
    authored_name, authored_shown, name_slot, shown_from_host, Button, Children, Column,
    ContainerError, Group, Heading, Kit, Name, Origin, Row, Text, CONTAINER_MAX_CHILDREN,
    NODE_MAX_LEVELS,
};
use mosaic_kit_fake::{
    AgentDriver, InputDriver, Key, KitError, Mounted, Press, RecordedNode, RecordingKit,
};
use mosaic_semantics::{Limits, NodeId, Role, TreeError};

fn text<K: Kit>(kit: &K, label: &str) -> K::Node {
    let content = shown_from_host(name_slot!("content"), label, Origin::User).unwrap();
    kit.text(Text { content })
}

fn column<K: Kit>(kit: &K, items: Vec<K::Node>) -> K::Node {
    let children = Children::new(items).unwrap();
    kit.column(Column { children })
}

fn row<K: Kit>(kit: &K, items: Vec<K::Node>) -> K::Node {
    let children = Children::new(items).unwrap();
    kit.row(Row { children })
}

fn group<K: Kit>(kit: &K, name: Option<Name>, items: Vec<K::Node>) -> K::Node {
    let children = Children::new(items).unwrap();
    kit.group(Group { name, children })
}

/// Every element's role and name, in reading order, without the recorder's
/// root.
fn outline(ui: &Mounted<Clock, Sink>) -> Vec<(Role, Option<String>)> {
    let tree = ui.tree();
    tree.preorder()
        .into_iter()
        .skip(1)
        .map(|id| {
            let name = tree.resolve_name(id).unwrap();
            (
                tree.get(id).unwrap().role(),
                name.map(|t| t.as_str().to_owned()),
            )
        })
        .collect()
}

fn screen() -> Vec<RecordedNode> {
    let kit = &RecordingKit;
    vec![column(
        kit,
        vec![
            kit.heading(Heading {
                content: authored_shown!("Checkout"),
                level: mosaic_kit::HeadingLevel::One,
            }),
            group(
                kit,
                Some(authored_name!("Delivery")),
                vec![
                    text(kit, "Street"),
                    group(kit, None, vec![text(kit, "City")]),
                ],
            ),
            row(kit, vec![save(false), text(kit, "Total")]),
        ],
    )]
}

#[test]
fn containers_are_recorded_mounted_and_read_in_order() {
    let nodes = screen();
    assert!(matches!(nodes[0], RecordedNode::Column(_)));
    let ui = mount(nodes, &Sink::default());
    assert_eq!(
        lines(ui.tree()),
        [
            "Checkout, heading, level 1",
            "Delivery, group",
            "Street",
            "City",
            "Delivery, end of group",
            "Save, button",
            "Total",
        ]
    );
    let named = |role, name: &str| (role, Some(name.to_owned()));
    assert_eq!(
        outline(&ui),
        [
            (Role::Group, None),
            named(Role::Heading, "Checkout"),
            named(Role::Group, "Delivery"),
            named(Role::Text, "Street"),
            (Role::Group, None),
            named(Role::Text, "City"),
            (Role::Group, None),
            named(Role::Button, "Save"),
            named(Role::Text, "Total"),
        ]
    );
    // One top-level node, and the button inside it is still the recorder's.
    assert_eq!(ui.items().len(), 1);
    assert_eq!(ui.buttons().len(), 1);
    assert_eq!(ui.tree().children(ui.items()[0]).unwrap().len(), 3);
    assert_eq!(ui.focus_order(), ui.buttons());
    assert!(check(ui.tree(), &ui.focus_order()).is_empty());
}

#[test]
fn a_button_inside_containers_is_driven_and_a_container_is_not() {
    let sink = Sink::default();
    let mut ui = mount(screen(), &sink);
    let column = ui.items()[0];
    let [heading, delivery, row_id] = ui.tree().children(column).unwrap()[..] else {
        panic!("three children");
    };
    ui.key(Key::Tab).unwrap();
    assert_eq!(ui.key(Key::Enter), Ok(Some(Press::Dispatched)));
    assert_eq!(*sink.seen.borrow(), ["onSave"]);
    for container in [column, delivery, row_id] {
        assert_eq!(ui.press(container), Err(KitError::NotPressable));
        assert_eq!(
            ui.set_disabled(container, true),
            Err(KitError::NotPressable)
        );
        assert_eq!(
            ui.set_content(container, authored_shown!("No")),
            Err(KitError::NotText)
        );
        assert_eq!(ui.focus_by_person(container), Err(KitError::NotFocusable));
    }
    assert_eq!(ui.drawn_text(heading), Some("Checkout"));

    // Hiding a container hides what it holds, from everyone.
    ui.set_hidden(row_id, true).unwrap();
    assert!(ui.focus_order().is_empty());
    assert_eq!(ui.focused(), None);
    assert!(!lines(ui.tree()).iter().any(|l| l.starts_with("Total")));

    // Removing a named group takes its contents and both its lines.
    ui.remove(delivery).unwrap();
    assert_eq!(lines(ui.tree()), ["Checkout, heading, level 1"]);
    ui.remove(column).unwrap();
    assert!(ui.items().is_empty() && ui.buttons().is_empty());
    assert_eq!(ui.tree().len(), 1);
}

#[test]
fn an_empty_container_is_mounted_and_reported() {
    let kit = &RecordingKit;
    for empty in [
        column(kit, vec![]),
        row(kit, vec![]),
        group(kit, None, vec![]),
        group(kit, Some(authored_name!("Nothing")), vec![]),
    ] {
        let ui = mount(vec![empty], &Sink::default());
        let found: Vec<_> = check(ui.tree(), &[])
            .iter()
            .map(|f| (f.id, f.problem))
            .collect();
        assert_eq!(found, [(Some(ui.items()[0]), Problem::EmptyContainer)]);
    }
}

// ---- reading order equals insertion order -------------------------------------

/// A container tree as a test describes it, before any kit sees it.
enum Spec {
    Leaf(usize),
    /// Kind 0 column, 1 row, 2 unnamed group, 3 named group; its number.
    Box(u8, usize, Vec<Spec>),
}

/// Read a tree from bytes. Each leaf and group gets its own number, so no two
/// look alike and any swap shows. A stack, so the program cannot recurse, and
/// at most six containers open, so building it cannot either.
fn spec(program: &[u8]) -> Vec<Spec> {
    let mut open: Vec<(u8, usize, Vec<Spec>)> = vec![(0, 0, Vec::new())];
    let mut next = 1;
    for &byte in program {
        match byte % 7 {
            kind @ 0..=3 if open.len() < 6 => {
                open.push((kind, next, Vec::new()));
                next += 1;
            }
            4 if open.len() > 1 => {
                let (kind, number, items) = open.pop().unwrap();
                let parent = &mut open.last_mut().unwrap().2;
                parent.push(Spec::Box(kind, number, items));
            }
            _ => {
                open.last_mut().unwrap().2.push(Spec::Leaf(next));
                next += 1;
            }
        }
    }
    while open.len() > 1 {
        let (kind, number, items) = open.pop().unwrap();
        let parent = &mut open.last_mut().unwrap().2;
        parent.push(Spec::Box(kind, number, items));
    }
    open.pop().unwrap().2
}

/// What a reader must say, from the description alone.
fn expected(specs: &[Spec], out: &mut Vec<String>) {
    for spec in specs {
        match spec {
            Spec::Leaf(n) => out.push(format!("L{n}")),
            Spec::Box(kind, n, items) => {
                if *kind == 3 {
                    out.push(format!("G{n}, group"));
                }
                expected(items, out);
                if *kind == 3 {
                    out.push(format!("G{n}, end of group"));
                }
            }
        }
    }
}

fn build<K: Kit>(kit: &K, specs: &[Spec]) -> Vec<K::Node> {
    specs
        .iter()
        .map(|spec| match spec {
            Spec::Leaf(n) => text(kit, &format!("L{n}")),
            Spec::Box(kind, n, items) => {
                let items = build(kit, items);
                match kind {
                    0 => column(kit, items),
                    1 => row(kit, items),
                    2 => group(kit, None, items),
                    _ => {
                        let slot = name_slot!("name");
                        let name = slot.name(&format!("G{n}"), Origin::User).unwrap();
                        group(kit, Some(name), items)
                    }
                }
            }
        })
        .collect()
}

/// Whether what `kit` builds is read in the order it was described in.
fn read_in_order<K: Kit<Node = RecordedNode>>(kit: &K, program: &[u8]) -> bool {
    let specs = spec(program);
    let ui = mount(build(kit, &specs), &Sink::default());
    let mut want = Vec::new();
    expected(&specs, &mut want);
    lines(ui.tree()) == want
}

fn run_property(holds: impl Fn(&[u8]) -> bool + std::panic::RefUnwindSafe) -> Verdict {
    let options = PbtOptions {
        num_tests: 2000,
        is_ci: true,
        ..PbtOptions::default()
    };
    check_property(
        0x97b5_0001,
        &options,
        |rng| Ok(gen_bytes_slice(rng, 0, 48)),
        |program| holds(program),
        |value, _| (value, 0),
    )
}

#[test]
fn reading_order_equals_insertion_order() {
    let verdict = run_property(|p| read_in_order(&RecordingKit, p));
    assert_eq!(verdict, Verdict::Pass);
}

/// The property is not vacuous: many programs make two or more things to put
/// in order, inside a container.
#[test]
fn the_order_property_has_something_to_compare() {
    let compared = AtomicUsize::new(0);
    let _ = run_property(|p| {
        let nested = spec(p)
            .iter()
            .any(|s| matches!(s, Spec::Box(_, _, items) if items.len() > 1));
        compared.fetch_add(usize::from(nested), Ordering::Relaxed);
        true
    });
    let compared = compared.into_inner();
    assert!(compared > 500, "{compared}");
}

/// The negative control: a kit whose row draws its children from the end, as
/// a careless right-to-left layout might. The property must fail.
struct Reordering;

impl Kit for Reordering {
    type Node = RecordedNode;

    fn button(&self, button: Button) -> RecordedNode {
        RecordingKit.button(button)
    }

    fn text(&self, text: Text) -> RecordedNode {
        RecordingKit.text(text)
    }

    fn heading(&self, heading: Heading) -> RecordedNode {
        RecordingKit.heading(heading)
    }

    fn column(&self, column: Column<RecordedNode>) -> RecordedNode {
        RecordingKit.column(column)
    }

    fn row(&self, row: Row<RecordedNode>) -> RecordedNode {
        let children = Children::new(row.children.into_vec().into_iter().rev()).unwrap();
        RecordingKit.row(Row { children })
    }

    fn group(&self, group: Group<RecordedNode>) -> RecordedNode {
        RecordingKit.group(group)
    }
}

#[test]
fn a_kit_that_reorders_fails_the_property() {
    let verdict = run_property(|p| read_in_order(&Reordering, p));
    assert_ne!(verdict, Verdict::Pass);
}

// ---- bounds -------------------------------------------------------------------

/// The deepest node a kit can build, mounted under the recorder's root, is
/// exactly the tree's depth cap. It is checked, read, compared and dropped on
/// a small stack.
#[test]
fn the_deepest_tree_fits_the_default_limits_on_a_small_stack() {
    let worker = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {
            let kit = &RecordingKit;
            let mut node = text(kit, "Bottom");
            for level in 1..NODE_MAX_LEVELS {
                let name = Some(authored_name!("Box"));
                node = match level % 3 {
                    0 => column(kit, vec![node]),
                    1 => row(kit, vec![node]),
                    _ => group(kit, name, vec![node]),
                };
            }
            let refused = Children::new([node.clone()]);
            assert_eq!(
                refused,
                Err(ContainerError::TooDeep {
                    limit: NODE_MAX_LEVELS
                })
            );
            assert!(!format!("{node:?}").is_empty());
            let ui = mount(vec![node], &Sink::default());
            assert_eq!(ui.tree().len(), NODE_MAX_LEVELS as usize + 1);
            assert!(check(ui.tree(), &ui.focus_order()).is_empty());
            let said = lines(ui.tree());
            assert!(said.contains(&"Bottom".to_owned()));
            // One text, and two lines for each of the 21 named groups.
            assert_eq!(said.len(), 1 + 2 * 21);
        })
        .unwrap();
    worker.join().unwrap();
}

/// The fault: a tree with tighter budgets than the kit's refuses with its own
/// typed error, and no screen is mounted.
#[test]
fn a_tree_budget_refuses_containers() {
    let mount_with = |limits, nodes: Vec<RecordedNode>| {
        Mounted::new(1, limits, nodes, Clock::default(), Sink::default()).err()
    };
    let kit = &RecordingKit;
    let nested = || column(kit, vec![row(kit, vec![text(kit, "a")])]);
    let limits = |max_nodes, max_depth| Limits {
        max_nodes,
        max_depth,
        ..Limits::default()
    };
    assert_eq!(mount_with(limits(4, 4), vec![nested()]), None);
    assert_eq!(
        mount_with(limits(4, 3), vec![nested()]),
        Some(KitError::Tree(TreeError::TooDeep { limit: 3 }))
    );
    assert_eq!(
        mount_with(limits(3, 4), vec![nested()]),
        Some(KitError::Tree(TreeError::TooManyNodes { limit: 3 }))
    );
}

/// A full container is inside every default budget.
#[test]
fn a_full_container_mounts() {
    let kit = &RecordingKit;
    let items = (0..CONTAINER_MAX_CHILDREN)
        .map(|_| save(false))
        .collect::<Vec<_>>();
    let ui = mount(vec![column(kit, items)], &Sink::default());
    assert_eq!(ui.buttons().len(), CONTAINER_MAX_CHILDREN);
    let inside: Vec<NodeId> = ui.tree().children(ui.items()[0]).unwrap();
    assert_eq!(ui.focus_order(), inside);
}

// ---- fuzz ----------------------------------------------------------------------

/// Random containers, with random caps on the screen they are mounted on.
/// Either the mount is refused by a budget, or the screen reads in order, the
/// checker reports only empty containers, and a removed subtree leaves no
/// trace.
fn holds(input: &[u8]) -> bool {
    let (head, program) = input.split_at(input.len().min(2));
    let limits = Limits {
        max_nodes: 4 + u32::from(head.first().copied().unwrap_or(0)) % 40,
        max_depth: 2 + u32::from(head.get(1).copied().unwrap_or(0)) % 7,
        ..Limits::default()
    };
    let specs = spec(program);
    let nodes = build(&RecordingKit, &specs);
    let mut ui = match Mounted::new(1, limits, nodes, Clock::default(), Sink::default()) {
        Ok(ui) => ui,
        Err(KitError::Tree(TreeError::TooDeep { .. } | TreeError::TooManyNodes { .. })) => {
            return true
        }
        Err(_) => return false,
    };
    let mut want = Vec::new();
    expected(&specs, &mut want);
    let only_empty = |ui: &Mounted<Clock, Sink>| {
        check(ui.tree(), &ui.focus_order())
            .iter()
            .all(|f| f.problem == Problem::EmptyContainer)
    };
    if lines(ui.tree()) != want || !only_empty(&ui) {
        return false;
    }
    let all = ui.tree().preorder();
    let pick = program.first().map_or(0, |&b| usize::from(b) % all.len());
    if ui.remove(all[pick]).is_err() {
        return false;
    }
    ui.items().iter().all(|&id| ui.tree().get(id).is_ok()) && only_empty(&ui)
}

#[test]
fn fuzz_random_container_trees() {
    const ITERATIONS: usize = 5_000;
    let corpus = vec![
        vec![40u8, 6, 3, 5, 0, 5, 5, 4, 4],
        vec![0u8, 0, 0, 0, 0, 0, 0, 0, 0],
        vec![39u8, 5, 1, 4, 2, 4, 3, 4],
    ];
    let options = FuzzOptions {
        max_iterations: ITERATIONS,
        seed: 0x97b5_1001,
        max_input_len: 200,
        ..FuzzOptions::default()
    };
    let report = fuzz_target(&corpus, &options, |input, coverage| {
        coverage.record_edge(input.len());
        coverage.record_edge(201 + usize::from(input.first().copied().unwrap_or(0)));
        match std::panic::catch_unwind(|| holds(input)) {
            Ok(true) => FuzzOutcome::Pass,
            Ok(false) => FuzzOutcome::Crash {
                kind: "property".into(),
                frames: vec![],
            },
            Err(_) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec![],
            },
        }
    });
    assert_eq!(report.iterations, ITERATIONS);
    assert!(report.is_clean(), "{} crashes", report.crashes.len());
}

// ---- driven by vectors, by a person and by an agent ----------------------------

struct Stopped;

impl mosaic_host_vectors::run::Clock for Stopped {
    fn now_millis(&self) -> u64 {
        0
    }
}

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

fn vector(component: &str, props: &str, steps: &str, rest: &str) -> String {
    format!(
        r#"{{"schema":1,"vector":"containers","profiles":["all"],
        "fixture":{{"component":"{component}","props":{props}}},
        "steps":[{steps}],{rest},"realizable":true,"origin":"profile"}}"#
    )
}

const PAY: &str = r#"{"name":"Payment","children":[
    {"component":"Row","props":{"children":[
        {"component":"HostButton","props":{"label":"Pay","onClick":"onPay"}}]}},
    {"component":"Column","props":{"children":[]}}]}"#;

#[test]
fn a_group_vector_runs_for_a_person_and_an_agent() {
    let rest = r#""grant":{"actions":["invoke","focus"],"maxRisk":"irreversible",
        "text":["remote"],"acts":8},
        "expect":{"dispatched":[{"name":"onPay","payload":{}}],
        "portCalls":[],
        "tree":[{"present":{"role":"group","name":"Payment"}}],
        "transcript":["Payment, group","Pay, button","Payment, end of group"],
        "snapshot":[{"role":"group"},{"role":"group","name":"Payment"},{"role":"group"},
            {"role":"button","name":"Pay"},{"role":"group"}]}"#;
    let press = r#"{"act":{"role":"button","name":"Pay","action":"invoke"}}"#;
    let pass = (Some(Status::Pass), Some(Status::Pass));
    assert_eq!(drive_both(&vector("Group", PAY, press, rest)), pass);
    // The control: without the grant to invoke, the agent's run fails.
    let read_only = rest.replace(r#""actions":["invoke","focus"]"#, r#""actions":[]"#);
    let (_, agent) = drive_both(&vector("Group", PAY, press, &read_only));
    assert_ne!(agent, Some(Status::Pass));
}

#[test]
fn an_agent_can_do_nothing_to_a_group() {
    let rest = r#""grant":{"actions":["invoke","focus"],"maxRisk":"irreversible",
        "text":["remote"],"acts":8},
        "expect":{"dispatched":[],"portCalls":[],
        "tree":[{"present":{"role":"group","name":"Payment"}}]}"#;
    let act = r#"{"act":{"role":"group","name":"Payment","action":"invoke",
        "outcome":"out-of-grant"}}"#;
    let (_, agent) = drive_both(&vector("Group", PAY, act, rest));
    assert_eq!(agent, Some(Status::Pass));
}

#[test]
fn a_bad_container_fixture_is_never_mounted() {
    let rest = r#""drive":"input","expect":{"dispatched":[],"portCalls":[],
        "tree":[{"present":{"role":"group"}}]}"#;
    let status = |component: &str, props: &str| drive_both(&vector(component, props, "", rest)).0;
    // The control.
    assert_eq!(status("Column", r#"{"children":[]}"#), Some(Status::Pass));
    for (component, props) in [
        ("Column", r#"{}"#),
        ("Column", r#"{"children":1}"#),
        ("Column", r#"{"children":[1]}"#),
        ("Column", r#"{"children":[],"name":"N"}"#),
        ("Row", r#"{"children":[],"gap":1}"#),
        ("Group", r#"{"children":[],"name":1}"#),
        ("Group", r#"{"children":[],"name":""}"#),
        ("Group", r#"{"children":[],"name":"a\u202eb"}"#),
        ("Row", r#"{"children":[{"component":"Text"}]}"#),
        ("Row", r#"{"children":[{"props":{},"component":"Text"}]}"#),
        ("Row", r#"{"children":[{"component":"Nope","props":{}}]}"#),
        (
            "Row",
            r#"{"children":[{"component":"Text","props":{"content":""}}]}"#,
        ),
    ] {
        assert_ne!(
            status(component, props),
            Some(Status::Pass),
            "{component} {props}"
        );
    }
}

// ---------------------------------------------------------------------------
// A hand-built fixture may be as deep as it likes; the parser never saw it
// ---------------------------------------------------------------------------

/// The props of the outermost of `levels` nested columns, the innermost empty.
/// Built from the inside out, so building it takes no stack however deep it is.
fn nested_columns(levels: u32) -> JsonValue {
    let column =
        |children| JsonValue::Object(vec![("children".into(), JsonValue::Array(children))]);
    let mut props = column(Vec::new());
    for _ in 1..levels {
        let child = JsonValue::Object(vec![
            ("component".into(), JsonValue::String("Column".into())),
            ("props".into(), props),
        ]);
        props = column(vec![child]);
    }
    props
}

/// Take a value apart on the heap. The compiler's own drop of a nested value
/// recurses once per level, so simply dropping a very deep fixture would
/// overflow the test's stack, whatever the driver did with it. Each value's
/// children are moved onto a list first, so nothing dropped has any left.
fn dismantle(value: JsonValue) {
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        match value {
            JsonValue::Array(items) => pending.extend(items),
            JsonValue::Object(members) => pending.extend(members.into_iter().map(|(_, v)| v)),
            _ => {}
        }
    }
}

/// Mount `levels` nested columns with both drivers, on the test's own stack.
fn start_nested(levels: u32) -> [Result<Progress, DriveError>; 2] {
    let fixture = Fixture::Component {
        component: "Column".into(),
        props: nested_columns(levels),
    };
    let grant = VectorGrant::default();
    let mut input = InputDriver::new(Clock::default(), Sink::default());
    let mut agent = AgentDriver::new(
        Clock::default(),
        AgentSink::default(),
        Still,
        Audit::default(),
    );
    let started = [
        input.start(&fixture, Profile::Macos, &grant),
        agent.start(&fixture, Profile::Macos, &grant),
    ];
    // Before the caller asserts anything: a failed assertion would otherwise
    // drop the fixture the ordinary way while unwinding.
    if let Fixture::Component { props, .. } = fixture {
        dismantle(props);
    }
    started
}

#[test]
fn a_fixture_is_driven_up_to_the_depth_cap_and_refused_above_it() {
    assert_eq!(
        start_nested(NODE_MAX_LEVELS),
        [Ok(Progress::Done(StepOutcome::Done)); 2]
    );
    assert_eq!(
        start_nested(NODE_MAX_LEVELS + 1),
        [Err(DriveError::Failed); 2]
    );
    // Far past any stack: the driver stops at the cap instead of going down.
    assert_eq!(start_nested(100_000), [Err(DriveError::Failed); 2]);
}

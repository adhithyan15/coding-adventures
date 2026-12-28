//! Property and exhaustive tests of the tree's invariants.

use coding_adventures_test_bootstrap::pbt::{check_property, gen_bytes_slice, PbtOptions};
use coding_adventures_test_bootstrap::Verdict;
use mosaic_semantics::{
    authored_name, authored_shown, authored_text, ActionKind, Checked, ContainerRole, HeadingLevel,
    HeadingLevelError, Limits, Name, NameSlot, Node, Number, Origin, Primitive, Provenance,
    RiskClass, Role, SemanticTree, States, Text, TextClasses, TextError, TreeError, Value,
    ViewText, ViewValue, DEFAULT_MAX_DEPTH, DEFAULT_MAX_NODES, NAME_MAX_BYTES,
    SHOWN_TEXT_MAX_BYTES, SHOWN_TEXT_MAX_CHARS,
};
use std::collections::HashSet;

fn options() -> PbtOptions {
    PbtOptions {
        num_tests: 500,
        is_ci: true,
        ..PbtOptions::default()
    }
}

fn check(
    seed: u64,
    max_len: usize,
    property: impl Fn(&Vec<u8>) -> bool + std::panic::RefUnwindSafe,
) {
    let verdict = check_property(
        seed,
        &options(),
        |rng| Ok(gen_bytes_slice(rng, 0, max_len)),
        property,
        |value, _| (value, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
}

/// Any sequence of edits keeps the tree inside its limits, keeps every dead id
/// dead, and keeps the text total equal to what the live nodes hold.
#[test]
fn edits_preserve_the_invariants() {
    let limits = Limits {
        max_nodes: 12,
        max_depth: 4,
        max_text_bytes: 120,
        max_relations: 3,
        max_secret_bytes: 16,
    };
    check(0x5e4a_0001, 600, move |program| {
        let mut tree = SemanticTree::new(1, limits);
        let mut issued = Vec::new();
        let mut dead = HashSet::new();
        for step in program.as_chunks::<3>().0 {
            let (op, a, b) = (step[0] % 6, step[1] as usize, step[2] as usize);
            let pick = |i: usize| issued.get(i % issued.len().max(1)).copied();
            let text = "x".repeat(b % 40 + 1);
            let name = NameSlot::declare("label")
                .name(&text, Origin::User)
                .unwrap();
            let before = tree.preorder();
            let before_bytes = tree.text_bytes();
            let result = match op {
                0 => tree
                    .insert(pick(a), Node::button(name))
                    .map(|id| issued.push(id)),
                1 => match pick(a) {
                    Some(id) => tree.remove(id),
                    None => Ok(()),
                },
                2 => match pick(a) {
                    Some(id) => tree
                        .replace(id, Node::button(name))
                        .map(|new| issued.push(new)),
                    None => Ok(()),
                },
                3 => match pick(a) {
                    Some(id) => {
                        let value = Text::untrusted(&text, Origin::Remote).unwrap();
                        tree.set_value(id, Some(Value::Text(value)))
                    }
                    None => Ok(()),
                },
                4 => match pick(a) {
                    Some(id) => tree.rename(id, name).map(|done| {
                        issued.push(done.id);
                        issued.extend(done.dependents.iter().map(|d| d.1));
                    }),
                    None => Ok(()),
                },
                _ => match (pick(a), pick(b)) {
                    (Some(from), Some(to)) => {
                        tree.relate(from, mosaic_semantics::Relation::Controls, to)
                    }
                    _ => Ok(()),
                },
            };
            if result.is_err() && (tree.preorder() != before || tree.text_bytes() != before_bytes) {
                return false; // a refusal changed something
            }
            let live = tree.preorder();
            for &id in &issued {
                match tree.get(id) {
                    Ok(_) if dead.contains(&id) => return false,  // revived
                    Ok(_) if !live.contains(&id) => return false, // orphaned
                    Ok(_) => {}
                    Err(_) => {
                        dead.insert(id);
                    }
                }
            }
            let held: usize = live
                .iter()
                .map(|&id| {
                    let node = tree.get(id).unwrap();
                    let name = node
                        .name()
                        .and_then(Name::text)
                        .map_or(0, |t| t.as_str().len());
                    let value = match node.value() {
                        Some(Value::Text(t)) => t.as_str().len(),
                        _ => 0,
                    };
                    name + value
                })
                .sum();
            if held != tree.text_bytes()
                || held > limits.max_text_bytes
                || live.len() != tree.len()
                || live.len() > limits.max_nodes as usize
            {
                return false;
            }
            for &id in &live {
                let mut depth = 1;
                let mut at = id;
                while let Ok(Some(parent)) = tree.parent(at) {
                    at = parent;
                    depth += 1;
                }
                if depth > limits.max_depth || Some(at) != tree.root() {
                    return false;
                }
            }
        }
        true
    });
}

/// Whatever bytes arrive, an accepted name is visible, short and free of
/// controls; a refused one says so with a typed error.
#[test]
fn an_accepted_name_is_always_a_usable_name() {
    check(0x5e4a_0002, 1200, |bytes| {
        let text = String::from_utf8_lossy(bytes);
        match NameSlot::declare("label").name(&text, Origin::Remote) {
            Ok(name) => {
                let held = name.text().unwrap();
                held.as_str() == text
                    && held.provenance() == Provenance::Remote
                    && !text.trim().is_empty()
                    && text.len() <= mosaic_semantics::NAME_MAX_BYTES
                    && !text.chars().any(char::is_control)
            }
            Err(error) => !error.to_string().is_empty(),
        }
    });
}

/// Non-interference: two sensitive nodes that differ only in their value and
/// check mark give the same agent view and the same `Debug`, under every
/// grant.
#[test]
fn a_sensitive_value_never_shows() {
    check(0x5e4a_0003, 64, |bytes| {
        let secret = String::from_utf8_lossy(bytes);
        let number =
            Number::untrusted(f64::from(bytes.len() as u32), 0.0, 100.0, 1.0, Origin::User)
                .unwrap();
        let values = [
            None,
            Some(Value::Text(Text::untrusted(&secret, Origin::User).unwrap())),
            Some(Value::Text(
                Text::untrusted(&secret, Origin::Remote).unwrap(),
            )),
            Some(Value::Text(authored_text!("built in"))),
            Some(Value::Number(number)),
            Some(Value::Toggle(Checked::On)),
        ];
        let observe = |value: Option<Value>, checked: Option<Checked>, flag: Option<bool>| {
            let mut node = Node::named(Role::TextField, authored_name!("Password")).sensitive();
            if let Some(value) = value {
                node = node.with_value(value);
            }
            node = node.with_states(States {
                checked,
                selected: flag,
                expanded: flag,
                invalid: flag == Some(true),
                ..States::default()
            });
            let mut tree = SemanticTree::new(1, Limits::default());
            let id = tree.insert(None, node).unwrap();
            let grants = [
                TextClasses::default(),
                TextClasses::default().with_user().with_remote(),
            ];
            let views: Vec<_> = grants
                .iter()
                .map(|&g| tree.agent_view(id, g).unwrap())
                .collect();
            let printed = format!("{:?} {:?} {views:?}", tree.get(id).unwrap(), tree);
            (views, printed)
        };
        let baseline = observe(None, None, None);
        values.into_iter().all(|value| {
            [false, true].into_iter().all(|flag| {
                let seen = observe(value.clone(), Some(Checked::Mixed), Some(flag));
                seen.0 == baseline.0 && seen.1 == baseline.1
            })
        })
    });
}

/// Exhaustive over provenance x grant (3 x 4) for names, descriptions, text
/// values and numbers: decision O23.
#[test]
fn every_provenance_under_every_grant() {
    let grants = [
        (TextClasses::default(), false, false),
        (TextClasses::default().with_user(), true, false),
        (TextClasses::default().with_remote(), false, true),
        (TextClasses::default().with_user().with_remote(), true, true),
    ];
    for provenance in [Provenance::Authored, Provenance::User, Provenance::Remote] {
        for (grant, user, remote) in grants {
            let visible = match provenance {
                Provenance::Authored => true,
                Provenance::User => user,
                Provenance::Remote => remote,
            };
            let text = match provenance {
                Provenance::Authored => authored_text!("words"),
                Provenance::User => Text::untrusted("words", Origin::User).unwrap(),
                Provenance::Remote => Text::untrusted("words", Origin::Remote).unwrap(),
            };
            let name = match provenance {
                Provenance::Authored => authored_name!("words"),
                Provenance::User => NameSlot::declare("s").name("words", Origin::User).unwrap(),
                Provenance::Remote => NameSlot::declare("s")
                    .name("words", Origin::Remote)
                    .unwrap(),
            };
            let expected = if visible {
                ViewText::Shown {
                    text: "words".into(),
                    provenance,
                }
            } else {
                ViewText::Withheld { provenance }
            };
            let number = match provenance {
                Provenance::Authored => mosaic_semantics::authored_number!(5.0, 0.0, 9.0, 1.0),
                Provenance::User => Number::untrusted(5.0, 0.0, 9.0, 1.0, Origin::User).unwrap(),
                Provenance::Remote => {
                    Number::untrusted(5.0, 0.0, 9.0, 1.0, Origin::Remote).unwrap()
                }
            };
            let mut tree = SemanticTree::new(1, Limits::default());
            let node = Node::named(Role::TextField, name)
                .with_description(text.clone())
                .with_value(Value::Text(text));
            let id = tree.insert(None, node).unwrap();
            let view = tree.agent_view(id, grant).unwrap();
            assert_eq!(view.name, Some(expected.clone()));
            assert_eq!(view.description, Some(expected.clone()));
            assert_eq!(view.value, Some(ViewValue::Text(expected)));

            tree.set_value(id, Some(Value::Number(number))).unwrap();
            let view = tree.agent_view(id, grant).unwrap();
            assert_eq!(
                matches!(view.value, Some(ViewValue::Number { value, .. }) if value == 5.0),
                visible
            );
            assert_eq!(
                view.value == Some(ViewValue::Withheld { provenance }),
                !visible
            );
        }
    }
}

/// Exhaustive over the closed sets.
#[test]
fn every_role_and_action_round_trips_and_nothing_else_parses() {
    assert_eq!(Role::ALL.len(), 21);
    assert_eq!(ActionKind::ALL.len(), 11);
    for &role in Role::ALL {
        assert_eq!(Role::parse(role.as_str()), Ok(role));
        for bad in [
            role.as_str().to_uppercase(),
            format!("{} ", role.as_str()),
            format!("{}s", role.as_str()),
            role.as_str()[1..].to_string(),
        ] {
            assert!(Role::parse(&bad).is_err(), "{bad}");
        }
    }
    assert_eq!(
        Role::parse("buton").unwrap_err().to_string(),
        "unknown role"
    );
    assert_eq!(
        ActionKind::parse("click").unwrap_err().to_string(),
        "unknown action"
    );
    for &action in ActionKind::ALL {
        assert_eq!(ActionKind::parse(action.as_str()), Ok(action));
        assert!(ActionKind::parse(&action.as_str().to_uppercase()).is_err());
    }
}

/// An undeclared class reads as irreversible; a declaration classifies it;
/// a second declaration never lowers the first.
#[test]
fn risk_never_goes_down() {
    let classes = [
        None,
        Some(RiskClass::Safe),
        Some(RiskClass::Mutating),
        Some(RiskClass::Irreversible),
    ];
    let declare = |node: Node, class: Option<RiskClass>| match class {
        None => node.with_action(ActionKind::Invoke),
        Some(class) => node.with_declared_action(ActionKind::Invoke, class),
    };
    let base = || Node::named(Role::Link, authored_name!("Go"));
    assert_eq!(base().risk(ActionKind::Invoke), None);
    for first in classes {
        for second in classes {
            let node = declare(declare(base(), first), second);
            let expected = first.max(second).unwrap_or(RiskClass::Irreversible);
            assert_eq!(node.risk(ActionKind::Invoke), Some(expected));
        }
    }
}

/// The roster's `HostButton`: what its table says is what a button is.
#[test]
fn a_host_button_carries_its_semantics_table() {
    let table = Primitive::HostButton.semantics();
    assert_eq!(table.tag, "HostButton");
    assert_eq!(table.role, Role::Button);
    assert!(!table.names.is_empty() && !table.states.is_empty());
    let button = Node::button(authored_name!("Save"));
    assert_eq!(button.role(), Role::Button);
    assert_eq!(
        button.actions().collect::<Vec<_>>(),
        [
            (ActionKind::Invoke, RiskClass::Irreversible),
            (ActionKind::Focus, RiskClass::Safe),
            (ActionKind::ScrollIntoView, RiskClass::Safe),
        ]
    );
    assert_eq!(
        Primitive::ALL,
        [
            Primitive::HostButton,
            Primitive::Text,
            Primitive::Heading,
            Primitive::Column,
            Primitive::Row,
            Primitive::Group
        ]
    );
}

/// A name that no longer resolves is reported, not shown as something else.
#[test]
fn a_lost_label_is_reported() {
    let mut tree = SemanticTree::new(1, Limits::default());
    let root = tree
        .insert(None, Node::named(Role::Dialog, authored_name!("Edit")))
        .unwrap();
    let label = tree
        .insert(Some(root), Node::named(Role::Text, authored_name!("Title")))
        .unwrap();
    let field = tree
        .insert(
            Some(root),
            Node::named(Role::TextField, Name::labelled_by(label)),
        )
        .unwrap();
    assert_eq!(tree.resolve_name(field).unwrap().unwrap().as_str(), "Title");
    assert!(tree.dangling().is_empty());
    let name = tree.get(field).unwrap().name().unwrap();
    assert_eq!((name.label(), name.text()), (Some(label), None));
    assert!(format!("{name:?}").starts_with("Name::LabelledBy"));
    tree.remove(label).unwrap();
    assert_eq!(tree.resolve_name(field), Err(TreeError::Stale));
    assert_eq!(
        tree.dangling(),
        [(field, mosaic_semantics::Reference::Name)]
    );
    assert_eq!(
        tree.agent_view(field, TextClasses::default()).unwrap().name,
        Some(ViewText::Dangling)
    );
}

/// A primitive's undeclared `invoke` takes the component's declaration.
#[test]
fn a_component_can_declare_its_button() {
    for class in [
        RiskClass::Safe,
        RiskClass::Mutating,
        RiskClass::Irreversible,
    ] {
        let button =
            Node::button(authored_name!("Save")).with_declared_action(ActionKind::Invoke, class);
        assert_eq!(button.risk(ActionKind::Invoke), Some(class));
        // Naming the action again without a class does not undeclare it.
        let again = button.with_action(ActionKind::Invoke);
        assert_eq!(again.risk(ActionKind::Invoke), Some(class));
    }
}

/// Text and headings are read, not operated: their tables have no action and
/// no state, and the content is the name.
#[test]
fn text_and_heading_carry_their_semantics_tables() {
    for (primitive, tag, role) in [
        (Primitive::Text, "Text", Role::Text),
        (Primitive::Heading, "Heading", Role::Heading),
    ] {
        let table = primitive.semantics();
        assert_eq!((table.tag, table.role), (tag, role));
        assert!(table.states.is_empty() && table.actions.is_empty());
        assert!(!table.names.is_empty());
    }
    let text = Node::text(authored_shown!("Total"));
    assert_eq!((text.role(), text.level()), (Role::Text, None));
    assert_eq!(text.actions().count(), 0);
    for &level in HeadingLevel::ALL {
        let heading = Node::heading(authored_shown!("Total"), level);
        assert_eq!(
            (heading.role(), heading.level()),
            (Role::Heading, Some(level))
        );
        assert_eq!(heading.actions().count(), 0);
    }
}

#[test]
fn a_heading_level_is_one_two_or_three_and_nothing_else() {
    let accepted: Vec<u8> = (0..=u8::MAX)
        .filter_map(|n| HeadingLevel::new(n).ok())
        .map(HeadingLevel::number)
        .collect();
    assert_eq!(accepted, [1, 2, 3]);
    assert_eq!(HeadingLevel::new(4), Err(HeadingLevelError));
    assert_eq!(
        HeadingLevelError.to_string(),
        "a heading level is 1, 2 or 3"
    );
}

#[test]
fn a_heading_keeps_its_level_in_the_tree_and_the_agent_view() {
    let mut tree = SemanticTree::new(1, Limits::default());
    let id = tree
        .insert(
            None,
            Node::heading(authored_shown!("Total"), HeadingLevel::Two),
        )
        .unwrap();
    assert_eq!(tree.get(id).unwrap().level(), Some(HeadingLevel::Two));
    let view = tree.agent_view(id, TextClasses::default()).unwrap();
    assert_eq!(view.level, Some(HeadingLevel::Two));
    assert!(format!("{:?}", tree.get(id).unwrap()).contains("Two"));
}

/// The cap counts characters, so it does not depend on the script.
#[test]
fn shown_text_is_capped_in_characters() {
    let slot = NameSlot::declare("content");
    let limit = TextError::TooManyChars {
        limit: SHOWN_TEXT_MAX_CHARS,
    };
    for unit in ["x", "\u{e9}", "\u{5e9}", "\u{10400}"] {
        let at = unit.repeat(SHOWN_TEXT_MAX_CHARS);
        let shown = slot.shown(&at, Origin::User).unwrap();
        assert_eq!(shown.as_str(), at);
        assert_eq!(shown.provenance(), Provenance::User);
        let past = unit.repeat(SHOWN_TEXT_MAX_CHARS + 1);
        assert_eq!(slot.shown(&past, Origin::User), Err(limit));
    }
    // Past every byte bound too.
    let huge = "x".repeat(SHOWN_TEXT_MAX_BYTES + 1);
    assert_eq!(slot.shown(&huge, Origin::Remote), Err(limit));
    // The longer cap is for drawn text only.
    assert!(slot
        .name(&"x".repeat(NAME_MAX_BYTES + 1), Origin::User)
        .is_err());
    assert_eq!(limit.to_string(), "text is longer than 4096 characters");
}

#[test]
fn shown_text_follows_the_character_rules_of_a_name() {
    let slot = NameSlot::declare("content");
    for bad in ["", " ", "a\nb", "a\u{202e}b", "a\u{200b}b", " a", "\u{301}"] {
        assert!(slot.shown(bad, Origin::Remote).is_err(), "{bad:?}");
        assert_eq!(
            slot.shown(bad, Origin::Remote).is_err(),
            slot.name(bad, Origin::Remote).is_err()
        );
    }
    let shown = slot.shown("hunter2", Origin::User).unwrap();
    assert_eq!(format!("{shown:?}"), "ShownText(User, <redacted>)");
}

/// Containers hold children and do nothing else. A column and a row take no
/// name; a group may.
#[test]
fn containers_carry_their_semantics_tables() {
    for (primitive, tag, named) in [
        (Primitive::Column, "Column", false),
        (Primitive::Row, "Row", false),
        (Primitive::Group, "Group", true),
    ] {
        let table = primitive.semantics();
        assert_eq!((table.tag, table.role), (tag, Role::Group));
        assert!(table.states.is_empty() && table.actions.is_empty());
        assert_eq!(!table.names.is_empty(), named, "{tag}");
    }
    let group = Node::group(authored_name!("Address"));
    assert_eq!((group.role(), group.level()), (Role::Group, None));
    assert_eq!(group.actions().count(), 0);
}

/// The depth budget: a chain exactly at the default cap is taken, and one
/// more level is refused with a typed error and changes nothing.
#[test]
fn the_default_depth_cap_is_exact() {
    let mut tree = SemanticTree::new(1, Limits::default());
    let layout = || Node::container(ContainerRole::Group);
    let mut at = tree.insert(None, layout()).unwrap();
    for _ in 1..DEFAULT_MAX_DEPTH {
        at = tree.insert(Some(at), layout()).unwrap();
    }
    let full = tree.len();
    assert_eq!(full, DEFAULT_MAX_DEPTH as usize);
    assert_eq!(
        tree.insert(Some(at), layout()),
        Err(TreeError::TooDeep {
            limit: DEFAULT_MAX_DEPTH
        })
    );
    assert_eq!(tree.len(), full);
    assert_eq!(Limits::default().max_nodes, DEFAULT_MAX_NODES);
}

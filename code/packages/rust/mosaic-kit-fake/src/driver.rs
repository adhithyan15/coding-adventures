//! # The input driver: shared vectors against the recording kit
//!
//! This is the `input` mode of `mosaic-host-vectors`: what a person with a
//! pointer and a keyboard would do. The `agent` mode is `agent.rs`; the two
//! share how a fixture is built, how a target is found and how the screen is
//! observed, and nothing about how a step is performed.
//!
//! | Vector says | The driver does |
//! |---|---|
//! | `fixture: HostButton {label, onClick, disabled?}` | builds a `Button` through the kit and mounts it |
//! | `fixture: Text {content}` | builds a `Text` and mounts it |
//! | `fixture: Heading {content, level}` | builds a `Heading`; `level` is the number 1, 2 or 3 |
//! | `act invoke` | finds the one presented node with that role and name, and presses it |
//! | `act focus` | presses Tab until focus is on it |
//! | `remove` | takes the element off the screen, as the app would |
//! | any other action or step | `Unsupported`, so the vector is `NotLive` |
//!
//! A target that matches no node, or more than one, is `Refused`: a driver
//! never guesses which element a vector meant. One exception makes staleness
//! testable: an element found earlier in the same vector is remembered, so a
//! later step naming it still means **that** element, gone or not.
//!
//! The label or content enters as `Remote` text (it comes from a file),
//! through `name_from_host` or `shown_from_host`. One with nothing to say is a
//! failure, never an element with made-up text. A press on text or a heading
//! is `Refused`: there is nothing to press.
//!
//! The actor in an observation is read from the recorder's log, never assumed.
//!
//! A platform profile changes nothing here: the recorder has no platform.

use std::collections::BTreeSet;

use mosaic_a11y_check::{lines, visible};
use mosaic_host_vectors::json::JsonValue;
use mosaic_host_vectors::run::{Actor, Dispatch, DriveError, Driver, Observation, Progress};
use mosaic_host_vectors::schema::{
    Action, DriveMode, Fixture, Node as VectorNode, Profile, Role as VectorRole, State, Step,
    StepOutcome, Target, VectorGrant,
};
use mosaic_host_vectors::JsonNumber;
use mosaic_kit::{
    eligibility, name_from_host, name_slot, shown_from_host, Button, Children, Column,
    DispatchSink, EventName, Group, Heading, HeadingLevel, Ineligible as Ignored, Kit, NoAgent,
    Origin, Row, ShownText, Text, NODE_MAX_LEVELS,
};
use mosaic_semantics::{Checked, Limits, NodeId, Role, SemanticTree, States};

use crate::kit::{
    Key, KitError, Mounted, Press, RecordClock, RecordKind, RecordedBy, RecordedNode, RecordingKit,
};

/// Drives vectors through the recording kit, as a person would.
///
/// `C` is the recorder's clock and `S` the dispatch sink. Both are injected,
/// and a fresh copy of each is used for every vector.
pub struct InputDriver<C, S> {
    clock: C,
    sink: S,
    mounted: Option<Mounted<C, S>>,
    held: Held,
}

/// The elements found so far in this vector.
#[derive(Default)]
pub(crate) struct Held(Vec<(Target, NodeId)>);

impl Held {
    /// The element `target` names on `screen`, or the one it named before.
    pub(crate) fn resolve<C: RecordClock, S>(
        &mut self,
        screen: &Mounted<C, S>,
        target: &Target,
    ) -> Result<NodeId, DriveError> {
        if let Some(id) = screen.target(target) {
            self.0.retain(|(known, _)| known != target);
            self.0.push((target.clone(), id));
            return Ok(id);
        }
        let known = self.0.iter().find(|(known, _)| known == target);
        known.map(|&(_, id)| id).ok_or(DriveError::Refused)
    }
}

/// The screen a fixture describes, mounted under `tree_tag`.
pub(crate) fn mount<C: RecordClock, S>(
    fixture: &Fixture,
    tree_tag: u32,
    clock: C,
    sink: S,
) -> Result<Mounted<C, S>, DriveError> {
    let Fixture::Component { component, props } = fixture else {
        return Err(DriveError::Unsupported);
    };
    let node = node_from(component, props, 1)?;
    Mounted::new(tree_tag, Limits::default(), [node], clock, sink).map_err(|_| DriveError::Failed)
}

impl<C: RecordClock + Clone, S: DispatchSink<NoAgent> + Clone> InputDriver<C, S> {
    /// A driver that has mounted nothing yet.
    pub fn new(clock: C, sink: S) -> InputDriver<C, S> {
        InputDriver {
            clock,
            sink,
            mounted: None,
            held: Held::default(),
        }
    }
}

/// The `HostButton` props a fixture gave. An unknown, missing, repeated or
/// mistyped key fails: a misspelt prop must not be silently ignored.
fn button_from(props: &JsonValue) -> Option<Button> {
    let JsonValue::Object(members) = props else {
        return None;
    };
    let (mut label, mut on_click, mut disabled) = (None, None, None);
    for (key, value) in members {
        let repeated = match (key.as_str(), value) {
            ("label", JsonValue::String(text)) => label.replace(text).is_some(),
            ("onClick", JsonValue::String(text)) => on_click.replace(text).is_some(),
            ("disabled", JsonValue::Bool(flag)) => disabled.replace(*flag).is_some(),
            _ => return None,
        };
        if repeated {
            return None;
        }
    }
    Some(Button {
        name: name_from_host(name_slot!("label"), label?, Origin::Remote).ok()?,
        disabled: disabled.unwrap_or(false),
        on_click: EventName::new(on_click?).ok()?,
    })
}

/// Run-time content as a kit takes it.
fn content_from(raw: &str) -> Option<ShownText> {
    shown_from_host(name_slot!("content"), raw, Origin::Remote).ok()
}

/// The `Text` props a fixture gave, as strictly as [`button_from`].
fn text_from(props: &JsonValue) -> Option<Text> {
    let JsonValue::Object(members) = props else {
        return None;
    };
    match members.as_slice() {
        [(key, JsonValue::String(content))] if key == "content" => Some(Text {
            content: content_from(content)?,
        }),
        _ => None,
    }
}

/// The `Heading` props a fixture gave.
fn heading_from(props: &JsonValue) -> Option<Heading> {
    let JsonValue::Object(members) = props else {
        return None;
    };
    let (mut content, mut level) = (None, None);
    for (key, value) in members {
        let repeated = match (key.as_str(), value) {
            ("content", JsonValue::String(text)) => content.replace(text).is_some(),
            ("level", JsonValue::Number(number)) => level.replace(number).is_some(),
            _ => return None,
        };
        if repeated {
            return None;
        }
    }
    // A whole number only: 1.5 is not level 1.
    let number = match level? {
        JsonNumber::Integer(n) => u8::try_from(*n).ok()?,
        JsonNumber::UInteger(n) => u8::try_from(*n).ok()?,
        JsonNumber::Float(_) => return None,
    };
    Some(Heading {
        content: content_from(content?)?,
        level: HeadingLevel::new(number).ok()?,
    })
}

/// The `children` of a container fixture: a list of
/// `{"component": ..., "props": ...}`. `level` is the level of the container
/// that holds them, the fixture's own component being level 1.
/// [`Children::new`] applies the kit's own bounds.
fn children_from(value: &JsonValue, level: u32) -> Result<Children<RecordedNode>, DriveError> {
    let JsonValue::Array(items) = value else {
        return Err(DriveError::Failed);
    };
    let mut children = Vec::new();
    for item in items {
        let JsonValue::Object(members) = item else {
            return Err(DriveError::Failed);
        };
        let [(first, JsonValue::String(component)), (second, props)] = members.as_slice() else {
            return Err(DriveError::Failed);
        };
        if first != "component" || second != "props" {
            return Err(DriveError::Failed);
        }
        children.push(node_from(component, props, level + 1)?);
    }
    Children::new(children).map_err(|_| DriveError::Failed)
}

/// A `Column`, `Row` or `Group` fixture. Only a group takes a `name`.
fn container_from(
    component: &str,
    props: &JsonValue,
    level: u32,
) -> Result<RecordedNode, DriveError> {
    let JsonValue::Object(members) = props else {
        return Err(DriveError::Failed);
    };
    let (mut name, mut children) = (None, None);
    for (key, value) in members {
        let repeated = match (key.as_str(), value) {
            ("name", JsonValue::String(text)) if component == "Group" => {
                let cleaned = name_from_host(name_slot!("name"), text, Origin::Remote);
                name.replace(cleaned.map_err(|_| DriveError::Failed)?)
                    .is_some()
            }
            ("children", _) => children.replace(children_from(value, level)?).is_some(),
            _ => return Err(DriveError::Failed),
        };
        if repeated {
            return Err(DriveError::Failed);
        }
    }
    let children = children.ok_or(DriveError::Failed)?;
    Ok(match component {
        "Column" => RecordingKit.column(Column { children }),
        "Row" => RecordingKit.row(Row { children }),
        _ => RecordingKit.group(Group { name, children }),
    })
}

/// What a component fixture builds, at `level` levels down (the fixture's own
/// component is level 1).
///
/// A container recurses into its children, and a [`Fixture`] can be built by
/// hand with any depth at all: only the vector *parser* limits it. So the level
/// is checked here, before going further down, against the most levels the kit
/// accepts ([`NODE_MAX_LEVELS`]). Without this, a deep enough fixture would
/// overflow the stack and abort the process (CWE-674) before
/// [`Children::new`] ever got to refuse it.
fn node_from(component: &str, props: &JsonValue, level: u32) -> Result<RecordedNode, DriveError> {
    if level > NODE_MAX_LEVELS {
        return Err(DriveError::Failed);
    }
    let node = match component {
        "HostButton" => button_from(props).map(|b| RecordingKit.button(b)),
        "Text" => text_from(props).map(|t| RecordingKit.text(t)),
        "Heading" => heading_from(props).map(|h| RecordingKit.heading(h)),
        "Column" | "Row" | "Group" => return container_from(component, props, level),
        _ => return Err(DriveError::Unsupported),
    };
    node.ok_or(DriveError::Failed)
}

/// The vector format spells roles its own way. Exhaustive on purpose.
pub(crate) fn vector_role(role: Role) -> VectorRole {
    match role {
        Role::Button => VectorRole::Button,
        Role::Link => VectorRole::Link,
        Role::Text => VectorRole::Text,
        Role::Heading => VectorRole::Heading,
        Role::TextField => VectorRole::TextField,
        Role::Checkbox => VectorRole::Checkbox,
        Role::Radio => VectorRole::Radio,
        Role::Switch => VectorRole::Switch,
        Role::Slider => VectorRole::Slider,
        Role::List => VectorRole::List,
        Role::ListItem => VectorRole::ListItem,
        Role::Table => VectorRole::Table,
        Role::Row => VectorRole::Row,
        Role::Cell => VectorRole::Cell,
        Role::Dialog => VectorRole::Dialog,
        Role::Navigation => VectorRole::Navigation,
        Role::Region => VectorRole::Region,
        Role::Image => VectorRole::Image,
        Role::Status => VectorRole::Status,
        Role::Alert => VectorRole::Alert,
        Role::Group => VectorRole::Group,
    }
}

fn name_of(tree: &SemanticTree, id: NodeId) -> Option<String> {
    let text = tree.resolve_name(id).ok().flatten()?;
    Some(text.as_str().to_owned())
}

/// The states as the vector format lists them. A sensitive node reports only
/// that it is sensitive, never the states that follow from its value.
pub(crate) fn vector_states(states: States, secret: bool, presented: bool) -> Vec<State> {
    let flags = [
        (states.disabled, State::Disabled),
        (states.selected == Some(true) && !secret, State::Selected),
        (states.expanded == Some(true) && !secret, State::Expanded),
        (
            states.checked == Some(Checked::On) && !secret,
            State::Checked,
        ),
        (
            states.checked == Some(Checked::Mixed) && !secret,
            State::Mixed,
        ),
        (states.busy, State::Busy),
        (states.invalid && !secret, State::Invalid),
        (states.read_only, State::ReadOnly),
        (states.required, State::Required),
        // Inside a hidden element counts as hidden.
        (!presented, State::Hidden),
        (states.focused, State::Focused),
        (secret, State::Sensitive),
    ];
    flags.iter().filter(|f| f.0).map(|f| f.1).collect()
}

/// One node as the vector format describes it.
fn vector_node(tree: &SemanticTree, id: NodeId, presented: bool) -> Option<VectorNode> {
    let node = tree.get(id).ok()?;
    Some(VectorNode {
        role: vector_role(node.role()),
        name: name_of(tree, id),
        // No primitive on the roster has a value yet.
        value: None,
        states: vector_states(node.states(), node.is_sensitive(), presented),
    })
}

/// What the harness sees of a screen: the recorder's log and its tree. The
/// same for both modes, and none of it comes from a driver's own account.
pub(crate) fn observe<C: RecordClock, S>(screen: &Mounted<C, S>) -> Observation {
    let tree = screen.tree();
    let dispatched = screen
        .log()
        .iter()
        .filter_map(|record| match &record.kind {
            RecordKind::Dispatched(event) => Some(Dispatch {
                name: event.as_str().to_owned(),
                payload: JsonValue::Object(Vec::new()),
                actor: match record.by {
                    RecordedBy::Person | RecordedBy::PersonAtAgentFocus(_) => Actor::Person,
                    RecordedBy::Agent(_) => Actor::Agent,
                },
            }),
            RecordKind::DispatchFailed(_) | RecordKind::Ignored(_) => None,
        })
        .collect();
    let presented: BTreeSet<NodeId> = visible(tree).into_iter().collect();
    Observation {
        dispatched,
        port_calls: Vec::new(),
        props: None,
        tree: tree
            .preorder()
            .into_iter()
            .filter_map(|id| vector_node(tree, id, presented.contains(&id)))
            .collect(),
        transcript: lines(tree),
        snapshot: None,
        outcomes: None,
    }
}

impl<C: RecordClock, S> Mounted<C, S> {
    /// The one presented node with this role and name, if there is exactly
    /// one.
    pub(crate) fn target(&self, target: &Target) -> Option<NodeId> {
        let tree = self.tree();
        let mut matches = visible(tree).into_iter().filter(|&id| {
            tree.get(id)
                .is_ok_and(|node| vector_role(node.role()) == target.role)
                && name_of(tree, id).as_ref() == Some(&target.name)
        });
        let first = matches.next()?;
        matches.next().is_none().then_some(first)
    }
}

impl<C: RecordClock, S: DispatchSink<NoAgent>> Mounted<C, S> {
    /// Tab until `id` has focus; at most one full cycle.
    fn tab_to(&mut self, id: NodeId) -> Result<(), DriveError> {
        for _ in 0..=self.focus_order().len() {
            if self.focused() == Some(id) {
                return Ok(());
            }
            self.key::<NoAgent>(Key::Tab)
                .map_err(|_| DriveError::Failed)?;
        }
        // Not a tab stop: a person cannot focus it either.
        Err(DriveError::Refused)
    }
}

/// How a person finds out the same thing an agent is told.
fn met(why: Ignored) -> StepOutcome {
    match why {
        Ignored::Disabled => StepOutcome::RefusedDisabled,
        Ignored::Hidden => StepOutcome::Stale,
        Ignored::Unnamed | Ignored::Blocked => StepOutcome::Blocked,
    }
}

impl<C: RecordClock + Clone, S: DispatchSink<NoAgent> + Clone> Driver for InputDriver<C, S> {
    fn mode(&self) -> DriveMode {
        DriveMode::Input
    }

    fn start(
        &mut self,
        fixture: &Fixture,
        _: Profile,
        _: &VectorGrant,
    ) -> Result<Progress, DriveError> {
        // Whatever happens next, nothing of the last vector survives.
        self.mounted = None;
        self.held = Held::default();
        self.mounted = Some(mount(fixture, 1, self.clock.clone(), self.sink.clone())?);
        Ok(Progress::Done(StepOutcome::Done))
    }

    fn perform(&mut self, step: &Step) -> Result<Progress, DriveError> {
        let mounted = self.mounted.as_mut().ok_or(DriveError::Failed)?;
        let (target, action) = match step {
            Step::Remove { target } => {
                let id = self.held.resolve(mounted, target)?;
                mounted.remove(id).map_err(|_| DriveError::Refused)?;
                return Ok(Progress::Done(StepOutcome::Done));
            }
            Step::Act {
                target,
                action: action @ (Action::Invoke | Action::Focus),
                value: None,
                ..
            } => (target, *action),
            _ => return Err(DriveError::Unsupported),
        };
        let id = self.held.resolve(mounted, target)?;
        let outcome = match eligibility(mounted.tree(), id) {
            // The element is gone: there is nothing to press.
            Err(_) => StepOutcome::Stale,
            // A press is delivered even when it will be ignored, so that the
            // recorder's own refusal is what is tested.
            Ok(_) if action == Action::Invoke => match mounted.press::<NoAgent>(id) {
                Ok(Press::Dispatched) => StepOutcome::Done,
                Ok(Press::Ignored(why)) => met(why),
                // Text and headings have nothing to press.
                Err(KitError::NotPressable) => return Err(DriveError::Refused),
                Err(_) => return Err(DriveError::Failed),
            },
            Ok(Err(why)) => met(why),
            Ok(Ok(())) => {
                mounted.tab_to(id)?;
                StepOutcome::Done
            }
        };
        Ok(Progress::Done(outcome))
    }

    fn poll(&mut self) -> Result<Progress, DriveError> {
        Ok(Progress::Done(StepOutcome::Done))
    }

    fn observe(&mut self) -> Result<Observation, DriveError> {
        self.mounted.as_ref().map(observe).ok_or(DriveError::Failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::ClockFault;
    use mosaic_kit::{authored_name, Actor, SinkRefused};

    #[derive(Clone)]
    struct Still;
    impl RecordClock for Still {
        fn now_millis(&mut self) -> Result<u64, ClockFault> {
            Ok(0)
        }
    }
    #[derive(Clone)]
    struct Never;
    impl DispatchSink<NoAgent> for Never {
        fn dispatch(&mut self, _: &EventName, _: &Actor<NoAgent>) -> Result<(), SinkRefused> {
            Err(SinkRefused)
        }
    }

    /// A fixture builds one button, so two of a name are mounted directly: the
    /// driver must refuse to choose between them.
    #[test]
    fn two_buttons_of_one_name_are_not_a_target() {
        let button = || {
            RecordingKit.button(Button {
                name: authored_name!("Save"),
                disabled: false,
                on_click: EventName::new("onSave").expect("a literal"),
            })
        };
        let mounted = Mounted::new(1, Limits::default(), [button(), button()], Still, Never)
            .expect("two buttons fit");
        let mut input = InputDriver {
            clock: Still,
            sink: Never,
            mounted: Some(mounted),
            held: Held::default(),
        };
        let press = Step::Act {
            target: Target {
                role: VectorRole::Button,
                name: "Save".into(),
            },
            action: Action::Invoke,
            value: None,
            outcome: StepOutcome::Done,
        };
        assert_eq!(input.perform(&press), Err(DriveError::Refused));
    }

    /// A person meets the same reasons an agent is told. No primitive on the
    /// roster can put a button behind a modal or lose its label yet, so this
    /// is all that checks these two.
    #[test]
    fn each_reason_for_ignoring_has_its_outcome() {
        assert_eq!(met(Ignored::Disabled), StepOutcome::RefusedDisabled);
        assert_eq!(met(Ignored::Hidden), StepOutcome::Stale);
        assert_eq!(met(Ignored::Unnamed), StepOutcome::Blocked);
        assert_eq!(met(Ignored::Blocked), StepOutcome::Blocked);
    }

    /// Every role has its own vector spelling.
    #[test]
    fn roles_map_one_to_one() {
        let mapped: BTreeSet<VectorRole> = Role::ALL.iter().map(|&r| vector_role(r)).collect();
        assert_eq!(mapped.len(), Role::ALL.len());
        assert_eq!(mapped.len(), VectorRole::ALL.len());
    }
}

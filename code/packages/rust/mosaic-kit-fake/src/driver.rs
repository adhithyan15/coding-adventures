//! # The input driver: shared vectors against the recording kit
//!
//! This is the `input` mode of `mosaic-host-vectors`: what a person with a
//! pointer and a keyboard would do. There is deliberately **no agent driver
//! here**. The agent surface is UI96 brick 8; until then the agent mode of
//! every UI vector is `NotLive`, and relabelling this driver as an agent would
//! be a false pass.
//!
//! | Vector says | The driver does |
//! |---|---|
//! | `fixture: HostButton {label, onClick, disabled?}` | builds a `Button` through the kit and mounts it |
//! | `fixture: Text {content}` | builds a `Text` and mounts it |
//! | `fixture: Heading {content, level}` | builds a `Heading`; `level` is the number 1, 2 or 3 |
//! | `act invoke` | finds the one presented node with that role and name, and presses it |
//! | `act focus` | presses Tab until focus is on it |
//! | any other action or step | `Unsupported`, so the vector is `NotLive` |
//!
//! A target that matches no node, or more than one, is `Refused`: a driver
//! never guesses which element a vector meant.
//!
//! The label or content enters as `Remote` text (it comes from a file),
//! through `name_from_host` or `shown_from_host`. One with nothing to say is a
//! failure, never an element with made-up text. A press on text or a heading
//! is `Refused`: there is nothing to press.
//!
//! A platform profile changes nothing here: the recorder has no platform.

use std::collections::BTreeSet;

use mosaic_a11y_check::{lines, visible};
use mosaic_host_vectors::json::JsonValue;
use mosaic_host_vectors::run::{Actor, Dispatch, DriveError, Driver, Observation, Progress};
use mosaic_host_vectors::schema::{
    Action, DriveMode, Fixture, Node as VectorNode, Profile, Role as VectorRole, State, Step,
    Target,
};
use mosaic_host_vectors::JsonNumber;
use mosaic_kit::{
    name_from_host, name_slot, shown_from_host, Button, DispatchSink, EventName, Heading,
    HeadingLevel, Kit, Origin, ShownText, Text,
};
use mosaic_semantics::{Checked, Limits, NodeId, Role, SemanticTree};

use crate::kit::{
    Ignored, Key, KitError, Mounted, Press, RecordClock, RecordKind, RecordedNode, RecordingKit,
};

/// Drives vectors through the recording kit, as a person would.
///
/// `C` is the recorder's clock and `S` the dispatch sink. Both are injected,
/// and a fresh copy of each is used for every vector.
pub struct InputDriver<C, S> {
    clock: C,
    sink: S,
    mounted: Option<Mounted<C, S>>,
}

impl<C: RecordClock + Clone, S: DispatchSink + Clone> InputDriver<C, S> {
    /// A driver that has mounted nothing yet.
    pub fn new(clock: C, sink: S) -> InputDriver<C, S> {
        InputDriver {
            clock,
            sink,
            mounted: None,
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

/// What a component fixture builds.
fn node_from(component: &str, props: &JsonValue) -> Result<RecordedNode, DriveError> {
    let node = match component {
        "HostButton" => button_from(props).map(|b| RecordingKit.button(b)),
        "Text" => text_from(props).map(|t| RecordingKit.text(t)),
        "Heading" => heading_from(props).map(|h| RecordingKit.heading(h)),
        _ => return Err(DriveError::Unsupported),
    };
    node.ok_or(DriveError::Failed)
}

/// The vector format spells roles its own way. Exhaustive on purpose.
fn vector_role(role: Role) -> VectorRole {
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

/// One node as the vector format describes it. Sensitive nodes report only
/// that they are sensitive, never the states that follow from the value.
fn vector_node(tree: &SemanticTree, id: NodeId, presented: bool) -> Option<VectorNode> {
    let node = tree.get(id).ok()?;
    let states = node.states();
    let secret = node.is_sensitive();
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
    Some(VectorNode {
        role: vector_role(node.role()),
        name: name_of(tree, id),
        // No primitive on the roster has a value yet.
        value: None,
        states: flags.iter().filter(|f| f.0).map(|f| f.1).collect(),
    })
}

impl<C: RecordClock, S: DispatchSink> Mounted<C, S> {
    /// The one presented node with this role and name, if there is exactly
    /// one.
    fn target(&self, target: &Target) -> Option<NodeId> {
        let tree = self.tree();
        let mut matches = visible(tree).into_iter().filter(|&id| {
            tree.get(id)
                .is_ok_and(|node| vector_role(node.role()) == target.role)
                && name_of(tree, id).as_ref() == Some(&target.name)
        });
        let first = matches.next()?;
        matches.next().is_none().then_some(first)
    }

    /// Tab until `id` has focus; at most one full cycle.
    fn tab_to(&mut self, id: NodeId) -> Result<(), DriveError> {
        for _ in 0..=self.focus_order().len() {
            if self.focused() == Some(id) {
                return Ok(());
            }
            self.key(Key::Tab).map_err(|_| DriveError::Failed)?;
        }
        // Not a tab stop: a person cannot focus it either.
        Err(DriveError::Refused)
    }
}

impl<C: RecordClock + Clone, S: DispatchSink + Clone> Driver for InputDriver<C, S> {
    fn mode(&self) -> DriveMode {
        DriveMode::Input
    }

    fn start(&mut self, fixture: &Fixture, _: Profile) -> Result<Progress, DriveError> {
        // Whatever happens next, nothing of the last vector survives.
        self.mounted = None;
        let Fixture::Component { component, props } = fixture else {
            return Err(DriveError::Unsupported);
        };
        let node = node_from(component, props)?;
        let mounted = Mounted::new(
            1,
            Limits::default(),
            [node],
            self.clock.clone(),
            self.sink.clone(),
        )
        .map_err(|_| DriveError::Failed)?;
        self.mounted = Some(mounted);
        Ok(Progress::Done)
    }

    fn perform(&mut self, step: &Step) -> Result<Progress, DriveError> {
        let mounted = self.mounted.as_mut().ok_or(DriveError::Failed)?;
        let Step::Act {
            target,
            action: action @ (Action::Invoke | Action::Focus),
            value: None,
        } = step
        else {
            return Err(DriveError::Unsupported);
        };
        let id = mounted.target(target).ok_or(DriveError::Refused)?;
        if *action == Action::Focus {
            mounted.tab_to(id)?;
        } else {
            match mounted.press(id) {
                // A person's press on a disabled button does nothing. That is
                // the behaviour under test, not an error.
                Ok(Press::Dispatched | Press::Ignored(Ignored::Disabled)) => {}
                Ok(Press::Ignored(Ignored::Hidden)) => return Err(DriveError::Refused),
                Err(KitError::NotPressable) => return Err(DriveError::Refused),
                Err(_) => return Err(DriveError::Failed),
            }
        }
        Ok(Progress::Done)
    }

    fn poll(&mut self) -> Result<Progress, DriveError> {
        Ok(Progress::Done)
    }

    fn observe(&mut self) -> Result<Observation, DriveError> {
        let mounted = self.mounted.as_ref().ok_or(DriveError::Failed)?;
        let tree = mounted.tree();
        let dispatched = mounted
            .log()
            .iter()
            .filter_map(|record| match &record.kind {
                RecordKind::Dispatched(event) => Some(Dispatch {
                    name: event.as_str().to_owned(),
                    payload: JsonValue::Object(Vec::new()),
                    actor: Actor::Person,
                }),
                RecordKind::DispatchFailed(_) | RecordKind::Ignored(_) => None,
            })
            .collect();
        let presented: BTreeSet<NodeId> = visible(tree).into_iter().collect();
        Ok(Observation {
            dispatched,
            port_calls: Vec::new(),
            props: None,
            tree: tree
                .preorder()
                .into_iter()
                .filter_map(|id| vector_node(tree, id, presented.contains(&id)))
                .collect(),
            transcript: lines(tree),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::ClockFault;
    use mosaic_kit::{authored_name, SinkRefused};

    #[derive(Clone)]
    struct Still;
    impl RecordClock for Still {
        fn now_millis(&mut self) -> Result<u64, ClockFault> {
            Ok(0)
        }
    }
    #[derive(Clone)]
    struct Never;
    impl DispatchSink for Never {
        fn dispatch(&mut self, _: &EventName) -> Result<(), SinkRefused> {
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
        };
        let press = Step::Act {
            target: Target {
                role: VectorRole::Button,
                name: "Save".into(),
            },
            action: Action::Invoke,
            value: None,
        };
        assert_eq!(input.perform(&press), Err(DriveError::Refused));
    }

    /// Every role has its own vector spelling.
    #[test]
    fn roles_map_one_to_one() {
        let mapped: BTreeSet<VectorRole> = Role::ALL.iter().map(|&r| vector_role(r)).collect();
        assert_eq!(mapped.len(), Role::ALL.len());
        assert_eq!(mapped.len(), VectorRole::ALL.len());
    }
}

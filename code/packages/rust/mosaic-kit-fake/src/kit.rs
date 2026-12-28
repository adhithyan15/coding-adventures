//! # The recording kit
//!
//! ## What happens on a press
//!
//! ```text
//!   room in the log? ──no──► LogFull      (no record, no action)
//!   read the clock   ──err─► Clock        (no time, no action)
//!   find the button  ──err─► Tree / NotPressable
//!   eligible?        ──no──► record Ignored(why)   (mosaic_kit::eligibility:
//!                            hidden, disabled, unnamed, behind a modal)
//!   hand the event to the sink, stamped Actor::Person ──err──► record DispatchFailed, return Sink
//!   record Dispatched
//! ```
//!
//! A sink that refuses is **not retried**: the kit cannot know whether the
//! event took effect, and pressing twice on a "send" button is worse than
//! reporting a failure.
//!
//! ## A person, not an agent
//!
//! [`Mounted::press`] and [`Mounted::key`] are what a pointer and a keyboard
//! do. A disabled button simply does nothing, as on a real screen. The agent
//! surface (`mosaic-agent`) has its own path, which refuses with a reason and
//! stamps its own actor; a [`Mounted`] is one of its hosts. Both ask
//! [`mosaic_kit::eligibility`], so they cannot disagree about what may be
//! operated.
//!
//! Each record says **who** the sink was told caused the event
//! ([`RecordedBy`]), taken from the actor in the very call. A test reads it
//! there rather than believing whoever did the driving.
//!
//! The person's path is generic over the agent stamp `A`, so it has no way to
//! say anything but [`Actor::Person`].
//!
//! A pointer press does **not** move keyboard focus; platforms differ, and no
//! profile says otherwise yet.

use std::collections::BTreeMap;
use std::fmt;

use mosaic_agent::{AgentHost, AgentStamp, GrantId, HostFault};
use mosaic_kit::{
    eligibility, is_presented, Actor, Button, DispatchSink, EventName, Heading,
    Ineligible as Ignored, Kit, SinkRefused, Text,
};
use mosaic_semantics::{
    ActionKind, ContainerRole, Limits, Node, NodeId, SemanticTree, ShownText, States, TreeError,
};

/// Most records one mounted screen keeps. A test that needs more is looping.
pub const MAX_RECORDS: usize = 4096;

/// The clock could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockFault;

/// The recorder's source of time, supplied by the caller.
pub trait RecordClock {
    /// Milliseconds from any fixed origin. The recorder stores what it is
    /// told and computes nothing with it, so a clock that jumps backwards is
    /// visible in the records and harms nothing.
    fn now_millis(&mut self) -> Result<u64, ClockFault>;
}

/// What the recording kit builds for one primitive: the props, as given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordedNode {
    /// A `HostButton`.
    Button(Button),
    /// A `Text`.
    Text(Text),
    /// A `Heading`.
    Heading(Heading),
}

/// The kit that records. It holds no state, so one value serves every render.
#[derive(Clone, Copy, Debug, Default)]
pub struct RecordingKit;

impl Kit for RecordingKit {
    type Node = RecordedNode;

    fn button(&self, button: Button) -> RecordedNode {
        RecordedNode::Button(button)
    }

    fn text(&self, text: Text) -> RecordedNode {
        RecordedNode::Text(text)
    }

    fn heading(&self, heading: Heading) -> RecordedNode {
        RecordedNode::Heading(heading)
    }
}

/// What a press did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// The sink took the event.
    Dispatched,
    /// Nothing was dispatched.
    Ignored(Ignored),
}

/// The keys the recorder understands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// Move focus forwards.
    Tab,
    /// Move focus backwards.
    ShiftTab,
    /// Activate the focused element.
    Enter,
    /// Activate the focused element.
    Space,
}

/// What a record says happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordKind {
    /// The event reached the sink.
    Dispatched(EventName),
    /// The sink refused the event.
    DispatchFailed(EventName),
    /// A press that did nothing.
    Ignored(Ignored),
}

/// Who the sink was told caused an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordedBy {
    /// A pointer or a keyboard.
    Person,
    /// A person's key after an agent, under this grant, had placed focus.
    /// `None` when the kit was told so by a caller and saw no grant itself.
    PersonAtAgentFocus(Option<GrantId>),
    /// The agent surface, under this grant.
    Agent(GrantId),
}

/// One line of the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// When, as the injected clock said.
    pub at_millis: u64,
    /// The button.
    pub id: NodeId,
    /// What happened.
    pub kind: RecordKind,
    /// Who did it.
    pub by: RecordedBy,
}

/// Why the recorder refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KitError {
    /// The semantic tree refused (a stale id, a limit).
    Tree(TreeError),
    /// The clock failed. Nothing was done.
    Clock(ClockFault),
    /// The sink refused the event. It is in the log and was not retried.
    Sink(SinkRefused),
    /// The log holds [`MAX_RECORDS`]. Nothing was done.
    LogFull,
    /// The node is not a button.
    NotPressable,
    /// The node is not a `Text` or a `Heading`.
    NotText,
    /// The node cannot take keyboard focus now.
    NotFocusable,
}

impl fmt::Display for KitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KitError::Tree(error) => write!(f, "{error}"),
            KitError::Clock(_) => f.write_str("the clock failed"),
            KitError::Sink(refused) => write!(f, "{refused}"),
            KitError::LogFull => f.write_str("the record log is full"),
            KitError::NotPressable => f.write_str("the node cannot be pressed"),
            KitError::NotText => f.write_str("the node shows no text"),
            KitError::NotFocusable => f.write_str("the node cannot be focused"),
        }
    }
}

impl std::error::Error for KitError {}

impl From<TreeError> for KitError {
    fn from(error: TreeError) -> KitError {
        KitError::Tree(error)
    }
}

/// A mounted screen: the semantic tree, what each button dispatches, what each
/// `Text` and `Heading` draws, and the injected clock and sink.
///
/// The recorder keeps what is **drawn** apart from what the tree **names**, as
/// a toolkit does (the label it paints and the accessibility name it sets are
/// two calls), so a test can hold the two against each other.
pub struct Mounted<C, S> {
    tree: SemanticTree,
    root: NodeId,
    /// Every node still mounted, in the order given.
    items: Vec<NodeId>,
    /// Buttons in the order they were given, removed ones included.
    buttons: Vec<NodeId>,
    drawn: BTreeMap<NodeId, ShownText>,
    on_click: BTreeMap<NodeId, EventName>,
    focused: Option<NodeId>,
    /// The grant under which an agent last placed focus. Only the person
    /// placing focus absolutely ([`Mounted::focus_by_person`]) clears it:
    /// not Tab, which is relative to where the agent left focus, and not an
    /// activation, which the app may have answered with no more than a
    /// prompt.
    agent_focus: Option<GrantId>,
    log: Vec<Record>,
    clock: C,
    sink: S,
}

impl<C: RecordClock, S> Mounted<C, S> {
    /// Mount `nodes` in order inside one unnamed group. Containers are not yet
    /// primitives, so the group belongs to the recorder.
    ///
    /// `tree_tag` must differ between screens alive at once (ids carry it).
    pub fn new(
        tree_tag: u32,
        limits: Limits,
        nodes: impl IntoIterator<Item = RecordedNode>,
        clock: C,
        sink: S,
    ) -> Result<Mounted<C, S>, KitError> {
        let mut tree = SemanticTree::new(tree_tag, limits);
        let root = tree.insert(None, Node::container(ContainerRole::Group))?;
        let mut items = Vec::new();
        let mut buttons = Vec::new();
        let mut drawn = BTreeMap::new();
        let mut on_click = BTreeMap::new();
        for node in nodes {
            // Every insert is bounded by the tree's limits, so a long or
            // endless iterator ends in `TooManyNodes`.
            let id = match node {
                RecordedNode::Button(button) => {
                    let states = States {
                        disabled: button.disabled,
                        ..States::default()
                    };
                    let node = Node::button(button.name).with_states(states);
                    let id = tree.insert(Some(root), node)?;
                    buttons.push(id);
                    on_click.insert(id, button.on_click);
                    id
                }
                RecordedNode::Text(Text { content }) => {
                    let id = tree.insert(Some(root), Node::text(content.clone()))?;
                    drawn.insert(id, content);
                    id
                }
                RecordedNode::Heading(Heading { content, level }) => {
                    let id = tree.insert(Some(root), Node::heading(content.clone(), level))?;
                    drawn.insert(id, content);
                    id
                }
            };
            items.push(id);
        }
        Ok(Mounted {
            tree,
            root,
            items,
            buttons,
            drawn,
            on_click,
            focused: None,
            agent_focus: None,
            log: Vec::new(),
            clock,
            sink,
        })
    }

    /// The semantic tree, to read. Only the kit changes it.
    pub fn tree(&self) -> &SemanticTree {
        &self.tree
    }

    /// The group everything is mounted in.
    pub fn root(&self) -> NodeId {
        self.root
    }

    /// Everything still mounted, in the order given.
    pub fn items(&self) -> &[NodeId] {
        &self.items
    }

    /// What a `Text` or `Heading` draws. `None` for anything else.
    pub fn drawn_text(&self, id: NodeId) -> Option<&str> {
        self.drawn.get(&id).map(ShownText::as_str)
    }

    /// The buttons still mounted, in the order given.
    pub fn buttons(&self) -> &[NodeId] {
        &self.buttons
    }

    /// The sink, so a test can look at its fake.
    pub fn sink(&self) -> &S {
        &self.sink
    }

    /// Everything that happened, oldest first.
    pub fn log(&self) -> &[Record] {
        &self.log
    }

    /// The element with keyboard focus.
    pub fn focused(&self) -> Option<NodeId> {
        self.focused
    }

    /// The order Tab walks: what [`Key::Tab`] actually uses (UI81: reading
    /// order, without hidden or disabled elements, nothing sorted or added).
    ///
    /// The recorder works this out for itself rather than asking the checker,
    /// so that `check(tree, focus_order())` compares two implementations.
    pub fn focus_order(&self) -> Vec<NodeId> {
        self.tree
            .preorder()
            .into_iter()
            .filter(|&id| {
                self.tree.get(id).is_ok_and(|node| {
                    node.risk(ActionKind::Focus).is_some() && !node.states().disabled
                }) && is_presented(&self.tree, id) == Ok(true)
            })
            .collect()
    }

    /// Press `id` with a pointer. The person named the target by pointing at
    /// it, whoever moved focus last.
    pub fn press<A>(&mut self, id: NodeId) -> Result<Press, KitError>
    where
        S: DispatchSink<A>,
    {
        self.press_as(id, Actor::Person, RecordedBy::Person)
    }

    /// Activate `id` for a person, saying how the target was chosen.
    fn press_as<A>(
        &mut self,
        id: NodeId,
        actor: Actor<A>,
        by: RecordedBy,
    ) -> Result<Press, KitError>
    where
        S: DispatchSink<A>,
    {
        if self.log.len() >= MAX_RECORDS {
            return Err(KitError::LogFull);
        }
        let at_millis = self.clock.now_millis().map_err(KitError::Clock)?;
        let eligible = eligibility(&self.tree, id)?;
        let event = self.on_click.get(&id).ok_or(KitError::NotPressable)?;
        let event = event.clone();
        let (kind, result) = match eligible {
            Err(why) => (RecordKind::Ignored(why), Ok(Press::Ignored(why))),
            Ok(()) => match self.sink.dispatch(&event, &actor) {
                Ok(()) => (RecordKind::Dispatched(event), Ok(Press::Dispatched)),
                Err(refused) => (
                    RecordKind::DispatchFailed(event),
                    Err(KitError::Sink(refused)),
                ),
            },
        };
        self.log.push(Record {
            at_millis,
            id,
            kind,
            by,
        });
        result
    }

    /// Press a key. `Enter` and `Space` press the focused button and return
    /// what that did; with nothing focused they do nothing. Once an agent has
    /// placed focus, **every** activation says so
    /// ([`Actor::PersonAtAgentFocus`]) until
    /// [`Mounted::focus_by_person`].
    pub fn key<A>(&mut self, key: Key) -> Result<Option<Press>, KitError>
    where
        S: DispatchSink<A>,
    {
        match key {
            Key::Tab | Key::ShiftTab => {
                let order = self.focus_order();
                let at = self
                    .focused
                    .and_then(|now| order.iter().position(|&id| id == now));
                let next = match (at, key) {
                    (_, _) if order.is_empty() => None,
                    (None, Key::Tab) => order.first().copied(),
                    (None, _) => order.last().copied(),
                    (Some(at), Key::Tab) => order.get((at + 1) % order.len()).copied(),
                    (Some(at), _) => order.get((at + order.len() - 1) % order.len()).copied(),
                };
                self.set_focus(next)?;
                Ok(None)
            }
            Key::Enter | Key::Space => {
                let Some(id) = self.focused else {
                    return Ok(None);
                };
                let (actor, by) = match self.agent_focus {
                    Some(grant) => (
                        Actor::PersonAtAgentFocus,
                        RecordedBy::PersonAtAgentFocus(Some(grant)),
                    ),
                    None => (Actor::Person, RecordedBy::Person),
                };
                self.press_as(id, actor, by).map(Some)
            }
        }
    }

    /// The person places focus **absolutely**: click-to-focus, or a screen
    /// reader moving its cursor to an element it has read out. The target is
    /// their own choice, so this, and nothing else, clears the mark an agent
    /// left. Nothing is activated.
    ///
    /// Only for the code that stands for the person's input. An element Tab
    /// could not reach is refused, and then nothing changes.
    pub fn focus_by_person(&mut self, id: NodeId) -> Result<(), KitError> {
        if !self.focus_order().contains(&id) {
            return Err(KitError::NotFocusable);
        }
        self.set_focus(Some(id))?;
        self.agent_focus = None;
        Ok(())
    }

    /// Move focus, keeping the `focused` state in the tree in step.
    fn set_focus(&mut self, to: Option<NodeId>) -> Result<(), KitError> {
        for (id, focused) in [(self.focused, false), (to, true)] {
            let Some(id) = id else { continue };
            let states = States {
                focused,
                ..self.tree.get(id)?.states()
            };
            self.tree.set_states(id, states)?;
        }
        self.focused = to;
        Ok(())
    }

    /// Render again with `disabled` changed. A disabled button loses focus.
    ///
    /// Only a button: the group is refused with [`KitError::NotPressable`],
    /// because `disabled` is not inherited yet and disabling it would leave
    /// its buttons working. When containers become primitives they must pass
    /// `disabled` down.
    pub fn set_disabled(&mut self, id: NodeId, disabled: bool) -> Result<(), KitError> {
        let current = self.tree.get(id)?.states();
        if !self.on_click.contains_key(&id) {
            return Err(KitError::NotPressable);
        }
        let states = States {
            disabled,
            ..current
        };
        self.tree.set_states(id, states)?;
        self.drop_unreachable_focus()
    }

    /// Render a `Text` or `Heading` again with new content, as when a bound
    /// slot changes. The element is replaced, so **the returned id is new**
    /// and the old one is stale. Its level and states stay.
    ///
    /// If the tree refuses (its text budget), nothing changes.
    pub fn set_content(&mut self, id: NodeId, content: ShownText) -> Result<NodeId, KitError> {
        let old = self.tree.get(id)?;
        let (level, states) = (old.level(), old.states());
        if !self.drawn.contains_key(&id) {
            return Err(KitError::NotText);
        }
        let node = match level {
            Some(level) => Node::heading(content.clone(), level),
            None => Node::text(content.clone()),
        };
        let new = self.tree.replace(id, node.with_states(states))?;
        self.drawn.remove(&id);
        self.drawn.insert(new, content);
        for item in &mut self.items {
            if *item == id {
                *item = new;
            }
        }
        Ok(new)
    }

    /// Render again with `hidden` changed, on any node or on the group.
    pub fn set_hidden(&mut self, id: NodeId, hidden: bool) -> Result<(), KitError> {
        let states = States {
            hidden,
            ..self.tree.get(id)?.states()
        };
        self.tree.set_states(id, states)?;
        self.drop_unreachable_focus()
    }

    fn drop_unreachable_focus(&mut self) -> Result<(), KitError> {
        match self.focused {
            Some(id) if !self.focus_order().contains(&id) => self.set_focus(None),
            _ => Ok(()),
        }
    }

    /// Unmount a node (or the group, with everything in it). Its id is stale
    /// from then on.
    pub fn remove(&mut self, id: NodeId) -> Result<(), KitError> {
        self.tree.remove(id)?;
        let tree = &self.tree;
        self.items.retain(|&i| tree.get(i).is_ok());
        self.buttons.retain(|&b| tree.get(b).is_ok());
        self.drawn.retain(|&d, _| tree.get(d).is_ok());
        self.on_click.retain(|&b, _| tree.get(b).is_ok());
        if self.focused.is_some_and(|f| tree.get(f).is_err()) {
            self.focused = None;
        }
        Ok(())
    }
}

/// The recorder as the screen an agent is let into. The surface has decided by
/// the time these are called; the recorder keeps its own limits (the log and
/// the clock) and writes down the actor it was given.
impl<C: RecordClock, S: DispatchSink<AgentStamp>> AgentHost for Mounted<C, S> {
    fn tree(&self) -> &SemanticTree {
        &self.tree
    }

    fn binding(&self, id: NodeId) -> Option<EventName> {
        self.on_click.get(&id).cloned()
    }

    fn focus(&mut self, id: NodeId, actor: &Actor<AgentStamp>) -> Result<(), HostFault> {
        // Focus that is already there was not placed by this request.
        if self.focused == Some(id) {
            return Ok(());
        }
        self.set_focus(Some(id)).map_err(|_| HostFault)?;
        if let Actor::Agent(stamp) = actor {
            self.agent_focus = Some(stamp.grant());
        }
        Ok(())
    }

    fn dispatch(
        &mut self,
        id: NodeId,
        event: &EventName,
        actor: &Actor<AgentStamp>,
    ) -> Result<(), HostFault> {
        if self.log.len() >= MAX_RECORDS {
            return Err(HostFault);
        }
        let at_millis = self.clock.now_millis().map_err(|_| HostFault)?;
        let by = match actor {
            // The surface only ever says `Agent`; the record is faithful to
            // any other caller all the same.
            Actor::Person => RecordedBy::Person,
            Actor::PersonAtAgentFocus => RecordedBy::PersonAtAgentFocus(self.agent_focus),
            Actor::Agent(stamp) => RecordedBy::Agent(stamp.grant()),
        };
        let sent = self.sink.dispatch(event, actor);
        let kind = match sent {
            Ok(()) => RecordKind::Dispatched(event.clone()),
            Err(_) => RecordKind::DispatchFailed(event.clone()),
        };
        self.log.push(Record {
            at_millis,
            id,
            kind,
            by,
        });
        sent.map_err(|_| HostFault)
    }
}

/// Counts only: records and names can hold text.
impl<C, S> fmt::Debug for Mounted<C, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Mounted")
            .field("nodes", &self.tree.len())
            .field("records", &self.log.len())
            .finish_non_exhaustive()
    }
}

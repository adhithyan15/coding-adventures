//! One element of the tree (UI96 section 5.1).
//!
//! A [`Node`] is built with a constructor that fixes its role and, for
//! anything but pure structure, demands a [`Name`]. Fields are private.
//!
//! | Field | Changes in place? |
//! |---|---|
//! | value, states | yes: the element is the same element |
//! | name | [`crate::SemanticTree::rename`]: same element, new generation, references follow |
//! | role, description, actions, sensitive | no: replace the node, which changes its generation, so an old reference is refused |

use crate::__private::NumberLiteral;
use std::fmt;

use crate::role::{ActionKind, ContainerRole, HeadingLevel, RiskClass, Role};
use crate::roster::Primitive;
use crate::text::{Name, Origin, Provenance, ShownText, Text};

/// A check mark, three ways.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checked {
    /// Not checked.
    Off,
    /// Checked.
    On,
    /// Partly checked.
    Mixed,
}

/// The states of an element. `None` means "this state does not apply".
///
/// `sensitive` is deliberately not here: it lives on the node, where no later
/// state update can clear it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct States {
    /// Cannot be operated now.
    pub disabled: bool,
    /// Selected or not.
    pub selected: Option<bool>,
    /// Expanded or collapsed.
    pub expanded: Option<bool>,
    /// Checked, unchecked or mixed.
    pub checked: Option<Checked>,
    /// Working; content may change.
    pub busy: bool,
    /// The value was rejected.
    pub invalid: bool,
    /// Can be read but not edited.
    pub read_only: bool,
    /// Must be filled in.
    pub required: bool,
    /// Not presented.
    pub hidden: bool,
    /// Has keyboard focus.
    pub focused: bool,
}

impl States {
    /// The states that can be shown for a secret. Each one dropped here can
    /// follow from the value: a check mark is the value, `invalid` says
    /// whether a guess was right, and `selected` and `expanded` can track
    /// what was typed (a suggestion list opening on a match).
    pub(crate) fn redacted(self) -> States {
        States {
            checked: None,
            selected: None,
            expanded: None,
            invalid: false,
            ..self
        }
    }
}

/// Why a number was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumberError {
    /// A part was NaN or infinite.
    NotFinite,
    /// The minimum was above the maximum.
    EmptyRange,
    /// The value was outside the range.
    OutOfRange,
    /// The step was zero or negative.
    BadStep,
}

impl fmt::Display for NumberError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            NumberError::NotFinite => "a number must be finite",
            NumberError::EmptyRange => "the minimum is above the maximum",
            NumberError::OutOfRange => "the value is outside the range",
            NumberError::BadStep => "the step must be positive",
        })
    }
}

impl std::error::Error for NumberError {}

/// A numeric value with its range and step.
///
/// A run-time number cannot claim the developer wrote it:
///
/// ```
/// use mosaic_semantics::{authored_number, Number, Origin};
/// let fixed = authored_number!(5.0, 0.0, 10.0, 1.0);
/// let typed = Number::untrusted(5.0, 0.0, 10.0, 1.0, Origin::User);
/// ```
///
/// ```compile_fail
/// use mosaic_semantics::{Number, Provenance};
/// let typed = Number::new(5.0, 0.0, 10.0, 1.0, Provenance::Authored);
/// ```
///
/// ```compile_fail
/// use mosaic_semantics::authored_number;
/// const PARSED: f64 = 5.0;
/// let fixed = authored_number!(PARSED, 0.0, 10.0, 1.0);
/// ```
#[derive(Clone, Copy, PartialEq)]
pub struct Number {
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    provenance: Provenance,
}

/// Developer numbers `(value, minimum, maximum, step)`, checked while
/// compiling. Only literals are taken.
#[macro_export]
macro_rules! authored_number {
    ($value:literal, $min:literal, $max:literal, $step:literal) => {{
        const _: () = ::core::assert!(
            $crate::__private::is_number($value, $min, $max, $step),
            "not a valid number"
        );
        struct L;
        impl $crate::__private::NumberLiteral for L {
            const VALUE: f64 = $value;
            const MIN: f64 = $min;
            const MAX: f64 = $max;
            const STEP: f64 = $step;
        }
        $crate::Number::__from::<L>()
    }};
}

impl Number {
    /// A run-time number: `min <= value <= max`, `step > 0`, all finite.
    pub const fn untrusted(
        value: f64,
        min: f64,
        max: f64,
        step: f64,
        origin: Origin,
    ) -> Result<Number, NumberError> {
        let provenance = match origin {
            Origin::User => Provenance::User,
            Origin::Remote => Provenance::Remote,
        };
        Number::checked(value, min, max, step, provenance)
    }

    /// For [`authored_number!`](crate::authored_number). Impossible numbers
    /// are a build error.
    #[doc(hidden)]
    pub const fn __from<L: NumberLiteral>() -> Number {
        const {
            let authored = Provenance::Authored;
            match Number::checked(L::VALUE, L::MIN, L::MAX, L::STEP, authored) {
                Ok(number) => number,
                Err(_) => panic!("not a valid number"),
            }
        }
    }

    pub(crate) const fn checked(
        value: f64,
        min: f64,
        max: f64,
        step: f64,
        provenance: Provenance,
    ) -> Result<Number, NumberError> {
        if !(value.is_finite() && min.is_finite() && max.is_finite() && step.is_finite()) {
            return Err(NumberError::NotFinite);
        }
        if min > max {
            return Err(NumberError::EmptyRange);
        }
        if value < min || value > max {
            return Err(NumberError::OutOfRange);
        }
        if step <= 0.0 {
            return Err(NumberError::BadStep);
        }
        Ok(Number {
            value,
            min,
            max,
            step,
            provenance,
        })
    }

    /// The value.
    pub fn value(&self) -> f64 {
        self.value
    }

    /// `(minimum, maximum, step)`.
    pub fn range(&self) -> (f64, f64, f64) {
        (self.min, self.max, self.step)
    }

    /// Who supplied it.
    pub fn provenance(&self) -> Provenance {
        self.provenance
    }
}

/// A number can be a PIN or a salary, so it is not printed either.
impl fmt::Debug for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Number({:?}, <redacted>)", self.provenance)
    }
}

/// The typed value of an element.
#[derive(Clone, PartialEq)]
pub enum Value {
    /// Text, with who wrote it.
    Text(Text),
    /// A number with range and step.
    Number(Number),
    /// A toggle state. Not content, so it has no provenance.
    Toggle(Checked),
}

impl Value {
    pub(crate) fn text_bytes(&self) -> usize {
        match self {
            Value::Text(text) => text.as_str().len(),
            Value::Number(_) | Value::Toggle(_) => 0,
        }
    }
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Text(text) => text.fmt(f),
            Value::Number(number) => number.fmt(f),
            Value::Toggle(_) => f.write_str("Toggle(<redacted>)"),
        }
    }
}

/// How urgently a live region is announced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Politeness {
    /// At the next pause.
    Polite,
    /// Now.
    Assertive,
}

/// Where an element is, for assistive technology. Never part of the agent
/// view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

/// The actions a node supports, one slot per [`ActionKind`].
/// `Some(None)` is "supported, class not declared".
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Actions([Option<Option<RiskClass>>; ActionKind::ALL.len()]);

/// An undeclared class counts as irreversible (UI96 section 5.5).
fn effective(declared: Option<RiskClass>) -> RiskClass {
    declared.unwrap_or(RiskClass::Irreversible)
}

/// One element of the semantic tree.
///
/// Not `Clone`: a copy of a stored container would be a nameless `Node` that a
/// caller could then give an action.
#[derive(PartialEq)]
pub struct Node {
    role: Role,
    name: Option<Name>,
    description: Option<Text>,
    value: Option<Value>,
    states: States,
    sensitive: bool,
    decorative: bool,
    actions: Actions,
    live: Option<Politeness>,
    modal: bool,
    bounds: Option<Bounds>,
    /// Set by [`Node::heading`] only.
    level: Option<HeadingLevel>,
}

impl Node {
    /// A copy for this crate's own use. A struct literal, so a new field
    /// cannot be forgotten.
    pub(crate) fn duplicate(&self) -> Node {
        Node {
            role: self.role,
            name: self.name.clone(),
            description: self.description.clone(),
            value: self.value.clone(),
            states: self.states,
            sensitive: self.sensitive,
            decorative: self.decorative,
            actions: self.actions,
            live: self.live,
            modal: self.modal,
            bounds: self.bounds,
            level: self.level,
        }
    }

    fn blank(role: Role, name: Option<Name>) -> Node {
        Node {
            role,
            name,
            description: None,
            value: None,
            states: States::default(),
            sensitive: false,
            decorative: false,
            actions: Actions::default(),
            live: None,
            modal: false,
            bounds: None,
            level: None,
        }
    }

    /// Any role, with its name.
    pub fn named(role: Role, name: Name) -> Node {
        Node::blank(role, Some(name))
    }

    /// Pure structure, which may go unnamed. It is a [`Structure`], not a
    /// `Node`: it cannot be given actions or a value.
    pub fn container(role: ContainerRole) -> Structure {
        Structure(Node::blank(role.into(), None))
    }

    /// An image that carries no meaning. It is always hidden.
    pub fn decorative_image() -> Structure {
        Structure(Node {
            decorative: true,
            ..Node::blank(Role::Image, None)
        })
    }

    /// A node with no name that could be operated or holds a value. The tree
    /// refuses it.
    pub(crate) fn is_unnamed_actionable(&self) -> bool {
        self.name.is_none()
            && (self.value.is_some() || self.sensitive || self.actions().next().is_some())
    }

    /// A kernel primitive with the role and actions of its semantics table.
    pub fn primitive(primitive: Primitive, name: Name) -> Node {
        let table = primitive.semantics();
        let mut node = Node::named(table.role, name);
        for &(kind, risk) in table.actions {
            node.declare(kind, risk);
        }
        node
    }

    /// A `HostButton`.
    pub fn button(name: Name) -> Node {
        Node::primitive(Primitive::HostButton, name)
    }

    /// A `Text`: static or bound text, which is its own name.
    pub fn text(content: ShownText) -> Node {
        Node::primitive(Primitive::Text, content.into_name())
    }

    /// A `Heading` at `level`. This is the only way to give a node a level.
    pub fn heading(content: ShownText, level: HeadingLevel) -> Node {
        Node {
            level: Some(level),
            ..Node::primitive(Primitive::Heading, content.into_name())
        }
    }

    /// A named `Group`. An unnamed one, like a `Column` or a `Row`, is pure
    /// structure: [`Node::container`] with [`ContainerRole::Group`].
    pub fn group(name: Name) -> Node {
        Node::primitive(Primitive::Group, name)
    }

    /// Add longer descriptive text.
    pub fn with_description(mut self, description: Text) -> Node {
        self.description = Some(description);
        self
    }

    /// Set the value.
    pub fn with_value(mut self, value: Value) -> Node {
        self.value = Some(value);
        self
    }

    /// Set the states.
    pub fn with_states(mut self, states: States) -> Node {
        self.states = states;
        self
    }

    /// Mark the value as a secret. There is no way to unmark it.
    pub fn sensitive(mut self) -> Node {
        self.sensitive = true;
        self
    }

    /// Support `kind` without declaring a class. It reads as irreversible,
    /// unless a class has been declared for it: that declaration stays, so
    /// `.with_declared_action(Invoke, Safe).with_action(Invoke)` is `Safe`.
    pub fn with_action(mut self, kind: ActionKind) -> Node {
        self.declare(kind, None);
        self
    }

    /// Support `kind` with a declared class. A declaration replaces "not
    /// declared" (that is how a component classifies a primitive's action);
    /// between two declarations the riskier one stays, so a later caller
    /// cannot lower it.
    pub fn with_declared_action(mut self, kind: ActionKind, risk: RiskClass) -> Node {
        self.declare(kind, Some(risk));
        self
    }

    fn declare(&mut self, kind: ActionKind, risk: Option<RiskClass>) {
        let slot = &mut self.actions.0[kind as usize];
        *slot = match *slot {
            // `Option` orders `None` below every class, and classes by risk.
            Some(old) => Some(old.max(risk)),
            None => Some(risk),
        };
    }

    /// Make this a live region.
    pub fn live(mut self, politeness: Politeness) -> Node {
        self.live = Some(politeness);
        self
    }

    /// Contain interaction (a modal dialog).
    pub fn modal(mut self) -> Node {
        self.modal = true;
        self
    }

    /// Set the geometry.
    pub fn with_bounds(mut self, bounds: Bounds) -> Node {
        self.bounds = Some(bounds);
        self
    }

    /// The heading level. `None` for everything but a heading built by
    /// [`Node::heading`].
    pub fn level(&self) -> Option<HeadingLevel> {
        self.level
    }

    /// The role.
    pub fn role(&self) -> Role {
        self.role
    }

    /// The name. `None` only for containers and decorative images.
    pub fn name(&self) -> Option<&Name> {
        self.name.as_ref()
    }

    /// The description.
    pub fn description(&self) -> Option<&Text> {
        self.description.as_ref()
    }

    /// The value, for trusted readers. Agents get [`crate::AgentNode`].
    pub fn value(&self) -> Option<&Value> {
        self.value.as_ref()
    }

    /// The states. A decorative image always reads as hidden.
    pub fn states(&self) -> States {
        States {
            hidden: self.states.hidden || self.decorative,
            ..self.states
        }
    }

    /// Whether the value is a secret.
    pub fn is_sensitive(&self) -> bool {
        self.sensitive
    }

    /// The class of `kind`, or `None` when the node does not support it.
    pub fn risk(&self, kind: ActionKind) -> Option<RiskClass> {
        self.actions.0[kind as usize].map(effective)
    }

    /// Every supported action with its class, in [`ActionKind::ALL`] order.
    pub fn actions(&self) -> impl Iterator<Item = (ActionKind, RiskClass)> + '_ {
        ActionKind::ALL
            .iter()
            .filter_map(move |&kind| self.risk(kind).map(|risk| (kind, risk)))
    }

    /// Live-region politeness.
    pub fn politeness(&self) -> Option<Politeness> {
        self.live
    }

    /// Whether it is modal.
    pub fn is_modal(&self) -> bool {
        self.modal
    }

    /// The geometry.
    pub fn bounds(&self) -> Option<Bounds> {
        self.bounds
    }

    pub(crate) fn set_name(&mut self, name: Name) {
        self.name = Some(name);
    }

    pub(crate) fn set_value(&mut self, value: Option<Value>) {
        self.value = value;
    }

    pub(crate) fn set_states(&mut self, states: States) {
        self.states = states;
    }

    pub(crate) fn keep_secret(&mut self) {
        self.sensitive = true;
    }

    /// Bytes of text this node adds to the tree's shared budget. A sensitive
    /// value adds none.
    pub(crate) fn text_bytes(&self) -> usize {
        let name = self.name.as_ref().and_then(Name::text);
        name.map_or(0, |t| t.as_str().len())
            + self.description.as_ref().map_or(0, |t| t.as_str().len())
            + self
                .value
                .as_ref()
                .filter(|_| !self.sensitive)
                .map_or(0, Value::text_bytes)
    }
}

/// An element with no name: a container or a decorative image. It has no
/// builder for an action, a value or a secret, so an agent can never be handed
/// something nameless to operate. [`crate::SemanticTree`] checks again on the
/// way in.
///
/// ```compile_fail,E0599
/// use mosaic_semantics::{ActionKind, ContainerRole, Node, RiskClass};
/// let group = Node::container(ContainerRole::Group)
///     .with_declared_action(ActionKind::Invoke, RiskClass::Safe);
/// ```
///
/// ```compile_fail,E0599
/// use mosaic_semantics::{Checked, Node, Value};
/// let picture = Node::decorative_image().with_value(Value::Toggle(Checked::On));
/// ```
///
/// ```compile_fail,E0599
/// use mosaic_semantics::Node;
/// let picture = Node::decorative_image().sensitive();
/// ```
#[derive(Debug, PartialEq)]
pub struct Structure(Node);

impl Structure {
    /// Add longer descriptive text.
    pub fn with_description(self, description: Text) -> Structure {
        Structure(self.0.with_description(description))
    }

    /// Set the states.
    pub fn with_states(self, states: States) -> Structure {
        Structure(self.0.with_states(states))
    }

    /// Make this a live region.
    pub fn live(self, politeness: Politeness) -> Structure {
        Structure(self.0.live(politeness))
    }

    /// Set the geometry.
    pub fn with_bounds(self, bounds: Bounds) -> Structure {
        Structure(self.0.with_bounds(bounds))
    }

    /// The role.
    pub fn role(&self) -> Role {
        self.0.role
    }
}

/// What [`SemanticTree::insert`](crate::SemanticTree::insert) and `replace`
/// take: a [`Node`] or a [`Structure`]. Sealed.
pub trait IntoNode: sealed::Sealed {}

impl IntoNode for Node {}
impl IntoNode for Structure {}

pub(crate) mod sealed {
    use super::{Node, Structure};

    /// Only this crate can name it, so only this crate can convert, even
    /// through a generic bound that brings [`Sealed`] into scope.
    pub struct Key;

    pub trait Sealed {
        fn into_node(self, key: Key) -> Node;
    }

    impl Sealed for Node {
        fn into_node(self, _: Key) -> Node {
            self
        }
    }

    impl Sealed for Structure {
        fn into_node(self, _: Key) -> Node {
            self.0
        }
    }
}

/// A sensitive node prints no trace of its value or check mark: not the
/// content, the kind, the provenance or whether there is one.
impl fmt::Debug for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut states = self.states();
        let mut out = f.debug_struct("Node");
        out.field("role", &self.role)
            .field("name", &self.name)
            .field("level", &self.level)
            .field("description", &self.description)
            .field("sensitive", &self.sensitive);
        if self.sensitive {
            states = states.redacted();
        } else {
            out.field("value", &self.value);
        }
        out.field("states", &states).finish_non_exhaustive()
    }
}

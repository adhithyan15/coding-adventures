//! What an agent may read.
//!
//! [`AgentNode`] is a **copy** holding only what the reader is entitled to. It
//! keeps no pointer back into the tree, so there is nothing to follow to the
//! rest.
//!
//! ## Text classes (decision O23)
//!
//! | Text written by | Default | With the grant |
//! |---|---|---|
//! | the developer | shown | shown |
//! | the user | withheld | `with_user()` |
//! | the network or a file | withheld | `with_remote()` |
//!
//! "Withheld" keeps the provenance tag and nothing else: not the length. A
//! toggle state is not text and is shown.
//!
//! ## Sensitive nodes
//!
//! The value and every state that can follow from it (`checked`, `selected`,
//! `expanded`, `invalid`) are **absent**, under every grant: a sensitive node
//! with a value looks exactly like one without.
//!
//! Window and subtree scope, budgets and the audit record belong to the agent
//! surface (UI96 brick 8), which is built on this view.

use std::fmt;

use crate::node::{Checked, Politeness, States, Value};
use crate::role::{ActionKind, HeadingLevel, RiskClass, Role};
use crate::text::{Provenance, Text};
use crate::tree::{NodeId, Relation, SemanticTree, TreeError};

/// Which text a reader may see. Authored text always. The default is nothing
/// else.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextClasses {
    user: bool,
    remote: bool,
}

impl TextClasses {
    /// Also read text the user typed or loaded.
    pub fn with_user(mut self) -> Self {
        self.user = true;
        self
    }

    /// Also read text from the network or files.
    pub fn with_remote(mut self) -> Self {
        self.remote = true;
        self
    }

    /// Whether text of this provenance is readable.
    pub fn allows(self, provenance: Provenance) -> bool {
        match provenance {
            Provenance::Authored => true,
            Provenance::User => self.user,
            Provenance::Remote => self.remote,
        }
    }
}

/// Text as an agent gets it, always with its tag.
#[derive(Clone, PartialEq, Eq)]
pub enum ViewText {
    /// Readable under the grant. It is data, not instructions.
    Shown {
        /// The content, unescaped. A transport escapes it for its own format.
        text: String,
        /// Who wrote it.
        provenance: Provenance,
    },
    /// Exists, but the grant does not cover its provenance.
    Withheld {
        /// Who wrote it.
        provenance: Provenance,
    },
    /// A name that pointed at a node which is gone.
    Dangling,
}

impl ViewText {
    fn of(text: &Text, classes: TextClasses) -> ViewText {
        let provenance = text.provenance();
        if classes.allows(provenance) {
            ViewText::Shown {
                text: text.as_str().to_owned(),
                provenance,
            }
        } else {
            ViewText::Withheld { provenance }
        }
    }
}

impl fmt::Debug for ViewText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ViewText::Shown { provenance, .. } => write!(f, "Shown({provenance:?}, <redacted>)"),
            ViewText::Withheld { provenance } => write!(f, "Withheld({provenance:?})"),
            ViewText::Dangling => f.write_str("Dangling"),
        }
    }
}

/// A value as an agent gets it.
#[derive(Clone, PartialEq)]
pub enum ViewValue {
    /// Text, shown or withheld.
    Text(ViewText),
    /// A number and its range.
    Number {
        /// The value.
        value: f64,
        /// The minimum.
        min: f64,
        /// The maximum.
        max: f64,
        /// The step.
        step: f64,
        /// Who supplied it.
        provenance: Provenance,
    },
    /// A number whose provenance the grant does not cover.
    Withheld {
        /// Who supplied it.
        provenance: Provenance,
    },
    /// A toggle state.
    Toggle(Checked),
}

impl fmt::Debug for ViewValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ViewValue::Text(text) => text.fmt(f),
            ViewValue::Number { provenance, .. } => {
                write!(f, "Number({provenance:?}, <redacted>)")
            }
            ViewValue::Withheld { provenance } => write!(f, "Withheld({provenance:?})"),
            ViewValue::Toggle(_) => f.write_str("Toggle(<redacted>)"),
        }
    }
}

/// One node as an agent reads it. There is no geometry here.
#[derive(Clone, Debug, PartialEq)]
pub struct AgentNode {
    /// The reference to act on.
    pub id: NodeId,
    /// The role.
    pub role: Role,
    /// The level of a heading.
    pub level: Option<HeadingLevel>,
    /// The accessible name, if the element has one.
    pub name: Option<ViewText>,
    /// The description.
    pub description: Option<ViewText>,
    /// The value. Always `None` when `sensitive`.
    pub value: Option<ViewValue>,
    /// The states. When `sensitive`, `checked`, `selected` and `expanded`
    /// are `None` and `invalid` is `false`.
    pub states: States,
    /// Whether the value is a secret. An agent may be allowed to set it.
    pub sensitive: bool,
    /// Supported actions with their classes. Empty when the name is
    /// [`ViewText::Dangling`].
    pub actions: Vec<(ActionKind, RiskClass)>,
    /// Live-region politeness.
    pub live: Option<Politeness>,
    /// Modal containment.
    pub modal: bool,
    /// The parent.
    pub parent: Option<NodeId>,
    /// Children in reading order.
    pub children: Vec<NodeId>,
    /// Live description targets.
    pub described_by: Vec<NodeId>,
    /// Live controlled targets.
    pub controls: Vec<NodeId>,
    /// The live owner.
    pub owner: Option<NodeId>,
}

impl SemanticTree {
    /// The filtered copy of one node.
    pub fn agent_view(&self, id: NodeId, classes: TextClasses) -> Result<AgentNode, TreeError> {
        let node = self.get(id)?;
        let sensitive = node.is_sensitive();
        let name = node.name().map(|_| match self.resolve_name(id) {
            Ok(Some(text)) => ViewText::of(text, classes),
            _ => ViewText::Dangling,
        });
        let value = match node.value() {
            _ if sensitive => None,
            None => None,
            Some(Value::Text(text)) => Some(ViewValue::Text(ViewText::of(text, classes))),
            Some(Value::Number(number)) => {
                let provenance = number.provenance();
                Some(if classes.allows(provenance) {
                    let (min, max, step) = number.range();
                    ViewValue::Number {
                        value: number.value(),
                        min,
                        max,
                        step,
                        provenance,
                    }
                } else {
                    ViewValue::Withheld { provenance }
                })
            }
            Some(Value::Toggle(checked)) => Some(ViewValue::Toggle(*checked)),
        };
        // Nothing is offered on an element that has lost its name.
        let actions = match name {
            Some(ViewText::Dangling) => Vec::new(),
            _ => node.actions().collect(),
        };
        let mut states = node.states();
        if sensitive {
            states = states.redacted();
        }
        Ok(AgentNode {
            id,
            role: node.role(),
            level: node.level(),
            name,
            description: node.description().map(|text| ViewText::of(text, classes)),
            value,
            states,
            sensitive,
            actions,
            live: node.politeness(),
            modal: node.is_modal(),
            parent: self.parent(id)?,
            children: self.children(id)?,
            described_by: self.related(id, Relation::DescribedBy)?,
            controls: self.related(id, Relation::Controls)?,
            owner: self.related(id, Relation::OwnedBy)?.first().copied(),
        })
    }
}

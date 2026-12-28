//! The closed sets: what an element *is* and what it can be asked to do.
//!
//! "Closed" means every backend can map every member, so an unknown spelling
//! is refused instead of passed through.

use std::fmt;

/// What an element is (UI96 section 5.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// `button`
    Button,
    /// `link`
    Link,
    /// `text`
    Text,
    /// `heading`
    Heading,
    /// `text-field`
    TextField,
    /// `checkbox`
    Checkbox,
    /// `radio`
    Radio,
    /// `switch`
    Switch,
    /// `slider`
    Slider,
    /// `list`
    List,
    /// `list-item`
    ListItem,
    /// `table`
    Table,
    /// `row`
    Row,
    /// `cell`
    Cell,
    /// `dialog`
    Dialog,
    /// `navigation`
    Navigation,
    /// `region`
    Region,
    /// `image`
    Image,
    /// `status`
    Status,
    /// `alert`
    Alert,
    /// `group`
    Group,
}

impl Role {
    /// Every member, in declaration order.
    pub const ALL: &'static [Role] = &[
        Role::Button,
        Role::Link,
        Role::Text,
        Role::Heading,
        Role::TextField,
        Role::Checkbox,
        Role::Radio,
        Role::Switch,
        Role::Slider,
        Role::List,
        Role::ListItem,
        Role::Table,
        Role::Row,
        Role::Cell,
        Role::Dialog,
        Role::Navigation,
        Role::Region,
        Role::Image,
        Role::Status,
        Role::Alert,
        Role::Group,
    ];

    /// The canonical spelling.
    pub const fn as_str(self) -> &'static str {
        match self {
            Role::Button => "button",
            Role::Link => "link",
            Role::Text => "text",
            Role::Heading => "heading",
            Role::TextField => "text-field",
            Role::Checkbox => "checkbox",
            Role::Radio => "radio",
            Role::Switch => "switch",
            Role::Slider => "slider",
            Role::List => "list",
            Role::ListItem => "list-item",
            Role::Table => "table",
            Role::Row => "row",
            Role::Cell => "cell",
            Role::Dialog => "dialog",
            Role::Navigation => "navigation",
            Role::Region => "region",
            Role::Image => "image",
            Role::Status => "status",
            Role::Alert => "alert",
            Role::Group => "group",
        }
    }

    /// Exact match only: no case folding, no trimming.
    pub fn parse(text: &str) -> Result<Role, UnknownRole> {
        Role::ALL
            .iter()
            .copied()
            .find(|member| member.as_str() == text)
            .ok_or(UnknownRole)
    }
}

/// What an element can be asked to do, by meaning, never by coordinate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionKind {
    /// `invoke`
    Invoke,
    /// `set-value`
    SetValue,
    /// `increment`
    Increment,
    /// `decrement`
    Decrement,
    /// `toggle`
    Toggle,
    /// `select`
    Select,
    /// `focus`
    Focus,
    /// `scroll-into-view`
    ScrollIntoView,
    /// `expand`
    Expand,
    /// `collapse`
    Collapse,
    /// `dismiss`
    Dismiss,
}

impl ActionKind {
    /// Every member, in declaration order.
    pub const ALL: &'static [ActionKind] = &[
        ActionKind::Invoke,
        ActionKind::SetValue,
        ActionKind::Increment,
        ActionKind::Decrement,
        ActionKind::Toggle,
        ActionKind::Select,
        ActionKind::Focus,
        ActionKind::ScrollIntoView,
        ActionKind::Expand,
        ActionKind::Collapse,
        ActionKind::Dismiss,
    ];

    /// The canonical spelling.
    pub const fn as_str(self) -> &'static str {
        match self {
            ActionKind::Invoke => "invoke",
            ActionKind::SetValue => "set-value",
            ActionKind::Increment => "increment",
            ActionKind::Decrement => "decrement",
            ActionKind::Toggle => "toggle",
            ActionKind::Select => "select",
            ActionKind::Focus => "focus",
            ActionKind::ScrollIntoView => "scroll-into-view",
            ActionKind::Expand => "expand",
            ActionKind::Collapse => "collapse",
            ActionKind::Dismiss => "dismiss",
        }
    }

    /// Exact match only: no case folding, no trimming.
    pub fn parse(text: &str) -> Result<ActionKind, UnknownAction> {
        ActionKind::ALL
            .iter()
            .copied()
            .find(|member| member.as_str() == text)
            .ok_or(UnknownAction)
    }
}

/// A role name that is not in the closed set. The input is not echoed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnknownRole;

impl fmt::Display for UnknownRole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("unknown role")
    }
}

impl std::error::Error for UnknownRole {}

/// The level of a heading: 1, 2 or 3 (UI97 brick 4).
///
/// A closed set, so a level outside it cannot be held by any value of this
/// type. A number from data goes through [`HeadingLevel::new`].
///
/// ```
/// use mosaic_semantics::{HeadingLevel, HeadingLevelError};
/// assert_eq!(HeadingLevel::new(2), Ok(HeadingLevel::Two));
/// assert_eq!(HeadingLevel::new(4), Err(HeadingLevelError));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum HeadingLevel {
    /// The title of the screen.
    One,
    /// A section.
    Two,
    /// A part of a section.
    Three,
}

impl HeadingLevel {
    /// Every level, in order.
    pub const ALL: &'static [HeadingLevel] =
        &[HeadingLevel::One, HeadingLevel::Two, HeadingLevel::Three];

    /// The level with this number.
    pub const fn new(number: u8) -> Result<HeadingLevel, HeadingLevelError> {
        match number {
            1 => Ok(HeadingLevel::One),
            2 => Ok(HeadingLevel::Two),
            3 => Ok(HeadingLevel::Three),
            _ => Err(HeadingLevelError),
        }
    }

    /// Its number, 1 to 3.
    pub const fn number(self) -> u8 {
        match self {
            HeadingLevel::One => 1,
            HeadingLevel::Two => 2,
            HeadingLevel::Three => 3,
        }
    }
}

/// A heading level outside 1 to 3. The number is not echoed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeadingLevelError;

impl fmt::Display for HeadingLevelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a heading level is 1, 2 or 3")
    }
}

impl std::error::Error for HeadingLevelError {}

/// An action name that is not in the closed set. The input is not echoed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnknownAction;

impl fmt::Display for UnknownAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("unknown action")
    }
}

impl std::error::Error for UnknownAction {}

/// How much harm an action can do (UI96 section 5.5). Ordered: a later
/// variant is riskier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RiskClass {
    /// Changes nothing that matters: focus, expand, scroll into view.
    Safe,
    /// Changes state: set a field, toggle a setting. Always audited.
    Mutating,
    /// Cannot be undone: delete, send, pay. Needs a capability or a person.
    /// An action with no declared class is treated as this.
    Irreversible,
}

/// The only roles that may exist without a name: pure structure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContainerRole {
    /// A list.
    List,
    /// An item of a list.
    ListItem,
    /// A table row.
    Row,
    /// A table cell.
    Cell,
    /// A grouping with no meaning of its own.
    Group,
}

impl From<ContainerRole> for Role {
    fn from(role: ContainerRole) -> Role {
        match role {
            ContainerRole::List => Role::List,
            ContainerRole::ListItem => Role::ListItem,
            ContainerRole::Row => Role::Row,
            ContainerRole::Cell => Role::Cell,
            ContainerRole::Group => Role::Group,
        }
    }
}

//! The kernel roster: each primitive and its semantics table (UI96 section
//! 5.2, first row of the refusal table).
//!
//! UI92 brick B0 (the public, exhaustive primitive enum) does not exist yet,
//! so the roster starts here with the primitive brick 6 names, and grows by
//! brick: `Text` and `Heading` came with UI97 brick 4, and the containers
//! `Column`, `Row` and `Group` with brick 5. Two rules of
//! the language keep an entry from lacking its table, and no macro is needed:
//!
//! | Mistake | What the compiler does |
//! |---|---|
//! | a new [`Primitive`] with no arm in [`Primitive::semantics`] | the `match` is not exhaustive |
//! | an arm whose table lacks a field | [`SemanticsTable`] has no `Default` |
//!
//! The control for the two tests below, a match with its table:
//!
//! ```
//! use mosaic_semantics::{ActionKind, NameSource, Primitive, Role, SemanticsTable, StateKind};
//! fn table(primitive: Primitive) -> SemanticsTable {
//!     match primitive {
//!         Primitive::HostButton => SemanticsTable {
//!             tag: "HostButton",
//!             role: Role::Button,
//!             names: &[NameSource::Authored],
//!             states: &[StateKind::Disabled],
//!             actions: &[(ActionKind::Invoke, None)],
//!         },
//!         Primitive::Text => SemanticsTable {
//!             tag: "Text",
//!             role: Role::Text,
//!             names: &[NameSource::Authored, NameSource::Slot],
//!             states: &[],
//!             actions: &[],
//!         },
//!         Primitive::Heading => SemanticsTable {
//!             tag: "Heading",
//!             role: Role::Heading,
//!             names: &[NameSource::Authored, NameSource::Slot],
//!             states: &[],
//!             actions: &[],
//!         },
//!         Primitive::Column => SemanticsTable {
//!             tag: "Column",
//!             role: Role::Group,
//!             names: &[],
//!             states: &[],
//!             actions: &[],
//!         },
//!         Primitive::Row => SemanticsTable {
//!             tag: "Row",
//!             role: Role::Group,
//!             names: &[],
//!             states: &[],
//!             actions: &[],
//!         },
//!         Primitive::Group => SemanticsTable {
//!             tag: "Group",
//!             role: Role::Group,
//!             names: &[NameSource::Authored, NameSource::Slot],
//!             states: &[],
//!             actions: &[],
//!         },
//!     }
//! }
//! ```
//!
//! A primitive with no table:
//!
//! ```compile_fail,E0004
//! use mosaic_semantics::{Primitive, SemanticsTable};
//! fn table(primitive: Primitive) -> SemanticsTable {
//!     match primitive {}
//! }
//! ```
//!
//! A table missing its actions:
//!
//! ```compile_fail,E0063
//! use mosaic_semantics::{NameSource, Role, SemanticsTable, StateKind};
//! let table = SemanticsTable {
//!     tag: "HostButton",
//!     role: Role::Button,
//!     names: &[NameSource::Authored],
//!     states: &[StateKind::Disabled],
//! };
//! ```

use crate::role::{ActionKind, RiskClass, Role};

/// Where a primitive's name may come from. There is no `Placeholder`
/// (decision O21).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameSource {
    /// A literal.
    Authored,
    /// A slot declared as a name source.
    Slot,
    /// Another node.
    LabelledBy,
}

/// A state a primitive can be in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateKind {
    /// Cannot be operated.
    Disabled,
    /// Has keyboard focus.
    Focused,
}

/// What a primitive means.
#[derive(Clone, Copy, Debug)]
pub struct SemanticsTable {
    /// The kernel tag, as written in `.mll`.
    pub tag: &'static str,
    /// Its role.
    pub role: Role,
    /// Where its name may come from.
    pub names: &'static [NameSource],
    /// The states it can be in.
    pub states: &'static [StateKind],
    /// Its actions, with the declared class. `None` is undeclared, which
    /// counts as irreversible.
    pub actions: &'static [(ActionKind, Option<RiskClass>)],
}

/// The kernel primitives that have semantics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Primitive {
    /// A button.
    HostButton,
    /// Static or bound text.
    Text,
    /// A heading, at level 1 to 3.
    Heading,
    /// Children one above another. Layout only.
    Column,
    /// Children side by side. Layout only.
    Row,
    /// Children that belong together, optionally named.
    Group,
}

impl Primitive {
    /// Every primitive on the roster.
    pub const ALL: &'static [Primitive] = &[
        Primitive::HostButton,
        Primitive::Text,
        Primitive::Heading,
        Primitive::Column,
        Primitive::Row,
        Primitive::Group,
    ];

    /// Its semantics table.
    pub const fn semantics(self) -> &'static SemanticsTable {
        match self {
            // A button's `invoke` is left undeclared on purpose: only the
            // component knows whether pressing it saves a draft or sends
            // money.
            Primitive::HostButton => &SemanticsTable {
                tag: "HostButton",
                role: Role::Button,
                names: &[
                    NameSource::Authored,
                    NameSource::Slot,
                    NameSource::LabelledBy,
                ],
                states: &[StateKind::Disabled, StateKind::Focused],
                actions: &[
                    (ActionKind::Invoke, None),
                    (ActionKind::Focus, Some(RiskClass::Safe)),
                    (ActionKind::ScrollIntoView, Some(RiskClass::Safe)),
                ],
            },
            // Text is read, not operated: no state of its own and no action.
            // Its name is the text itself, so there is no `LabelledBy`.
            Primitive::Text => &SemanticsTable {
                tag: "Text",
                role: Role::Text,
                names: &[NameSource::Authored, NameSource::Slot],
                states: &[],
                actions: &[],
            },
            Primitive::Heading => &SemanticsTable {
                tag: "Heading",
                role: Role::Heading,
                names: &[NameSource::Authored, NameSource::Slot],
                states: &[],
                actions: &[],
            },
            // A container holds children in reading order. It is never
            // operated, so it has no state and no action.
            //
            // A column and a row are layout only. They have no name, and
            // `Role::Group` here is the role of pure structure, which a reader
            // does not speak. `Role::Row` is a table's row and is not used: a
            // layout row holds no cells.
            Primitive::Column => &SemanticsTable {
                tag: "Column",
                role: Role::Group,
                names: &[],
                states: &[],
                actions: &[],
            },
            Primitive::Row => &SemanticsTable {
                tag: "Row",
                role: Role::Group,
                names: &[],
                states: &[],
                actions: &[],
            },
            Primitive::Group => &SemanticsTable {
                tag: "Group",
                role: Role::Group,
                names: &[
                    NameSource::Authored,
                    NameSource::Slot,
                    NameSource::LabelledBy,
                ],
                states: &[],
                actions: &[],
            },
        }
    }
}

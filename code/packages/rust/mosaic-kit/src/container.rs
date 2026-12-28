//! The props of `Column`, `Row` and `Group` (UI97 brick 5).
//!
//! A container holds children **in the order given, and that order is the
//! reading order**. A kit draws them in it, the semantic tree stores them in
//! it, a screen reader speaks them in it and an agent is shown them in it.
//! There is no "reverse" and no "order" property: a kit that wants another
//! picture must change what it is given.
//!
//! | Container | Drawn | Named | Heard | Seen by an agent |
//! |---|---|---|---|---|
//! | `Column` | one above another | never | nothing | structure only |
//! | `Row` | side by side | never | nothing | structure only |
//! | `Group` without a name | as a column | no | nothing | structure only |
//! | `Group` with a name | as a column | yes | its start and its end | its name |
//!
//! "Structure only" means an unnamed node of role `group` with its children:
//! an agent cannot tell a column from a row, and has nothing to do to either.
//!
//! ## The bounds, by construction
//!
//! Container values are recursive, so an unbounded one could overflow the
//! stack when it is compared, printed or dropped, long before any screen
//! refused it. The bounds are therefore checked where the value is **built**:
//! [`Children::new`] is the only way to make a list of children, and it fails
//! closed.
//!
//! ```text
//!   levels:   Column            3
//!             └─ Row            2
//!                └─ Text        1     (a leaf is one level)
//!
//!   nodes:    3 here. A container counts itself and everything inside it.
//! ```
//!
//! | Bound | Value | Why |
//! |---|---|---|
//! | [`CONTAINER_MAX_CHILDREN`] | 1,024 | children of one container |
//! | [`NODE_MAX_LEVELS`] | 63 | the tree's depth cap (64) less the one root a host mounts into |
//! | [`NODE_MAX_NODES`] | 9,999 | the tree's node cap (10,000) less that root |
//!
//! The semantic tree checks its own [`Limits`](mosaic_semantics::Limits)
//! again at mount, so a kit that reports a wrong [`Extent`] still cannot mount
//! past them.
//!
//! ```
//! use mosaic_kit::{authored_shown, Children, Column, Kit, Text};
//!
//! fn render<K: Kit>(kit: &K) -> Result<K::Node, mosaic_kit::ContainerError> {
//!     let children = Children::new([
//!         kit.text(Text { content: authored_shown!("First") }),
//!         kit.text(Text { content: authored_shown!("Second") }),
//!     ])?;
//!     Ok(kit.column(Column { children }))
//! }
//! ```

use std::fmt;

use mosaic_semantics::{Name, DEFAULT_MAX_DEPTH, DEFAULT_MAX_NODES};

/// Most children of one container.
pub const CONTAINER_MAX_CHILDREN: usize = 1024;

/// Most levels in one node, a leaf being one level.
pub const NODE_MAX_LEVELS: u32 = DEFAULT_MAX_DEPTH - 1;

/// Most nodes in one node, itself included.
pub const NODE_MAX_NODES: u32 = DEFAULT_MAX_NODES - 1;

/// How big a node is: its levels and its nodes.
///
/// The only values are a [`Extent::LEAF`] and what [`Children::extent`] works
/// out, so a kit passes it on rather than computing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent {
    levels: u32,
    nodes: u32,
}

impl Extent {
    /// A node that holds nothing: a button, a text, a heading.
    pub const LEAF: Extent = Extent {
        levels: 1,
        nodes: 1,
    };

    /// Levels, this node being one.
    pub fn levels(self) -> u32 {
        self.levels
    }

    /// Nodes, this one included.
    pub fn nodes(self) -> u32 {
        self.nodes
    }
}

/// What a kit's node must be able to say, so that containers of it are
/// bounded.
pub trait Nested {
    /// [`Extent::LEAF`], or a container's [`Children::extent`].
    fn extent(&self) -> Extent;
}

/// Why a container was refused. Numbers only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContainerError {
    /// More than [`CONTAINER_MAX_CHILDREN`] children.
    TooManyChildren {
        /// The limit.
        limit: usize,
    },
    /// The container would pass [`NODE_MAX_LEVELS`].
    TooDeep {
        /// The limit.
        limit: u32,
    },
    /// The container would pass [`NODE_MAX_NODES`].
    TooManyNodes {
        /// The limit.
        limit: u32,
    },
}

impl fmt::Display for ContainerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ContainerError::TooManyChildren { limit } => write!(f, "more than {limit} children"),
            ContainerError::TooDeep { limit } => write!(f, "nested deeper than {limit} levels"),
            ContainerError::TooManyNodes { limit } => write!(f, "more than {limit} nodes"),
        }
    }
}

impl std::error::Error for ContainerError {}

/// The children of a container, in reading order, within the bounds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Children<N> {
    items: Vec<N>,
    /// The extent of the container that holds them.
    extent: Extent,
}

impl<N: Nested> Children<N> {
    /// Keep `items` in the order given. Nothing is sorted, dropped or added:
    /// past a bound the whole list is refused.
    ///
    /// No more than one item past [`CONTAINER_MAX_CHILDREN`] is taken, so an
    /// endless source ends in an error.
    pub fn new(items: impl IntoIterator<Item = N>) -> Result<Children<N>, ContainerError> {
        let items: Vec<N> = items.into_iter().take(CONTAINER_MAX_CHILDREN + 1).collect();
        if items.len() > CONTAINER_MAX_CHILDREN {
            return Err(ContainerError::TooManyChildren {
                limit: CONTAINER_MAX_CHILDREN,
            });
        }
        let mut extent = Extent::LEAF;
        for child in &items {
            let child = child.extent();
            extent.levels = extent.levels.max(child.levels.saturating_add(1));
            extent.nodes = extent.nodes.saturating_add(child.nodes);
        }
        if extent.levels > NODE_MAX_LEVELS {
            return Err(ContainerError::TooDeep {
                limit: NODE_MAX_LEVELS,
            });
        }
        if extent.nodes > NODE_MAX_NODES {
            return Err(ContainerError::TooManyNodes {
                limit: NODE_MAX_NODES,
            });
        }
        Ok(Children { items, extent })
    }
}

impl<N> Children<N> {
    /// The children, in reading order.
    pub fn as_slice(&self) -> &[N] {
        &self.items
    }

    /// The children, in reading order, for a kit that takes them.
    pub fn into_vec(self) -> Vec<N> {
        self.items
    }

    /// The extent of the container that holds these children. A kit's
    /// container node reports this.
    pub fn extent(&self) -> Extent {
        self.extent
    }
}

/// The props of a `Column`: layout only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column<N> {
    /// Top to bottom, which is the reading order.
    pub children: Children<N>,
}

/// The props of a `Row`: layout only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row<N> {
    /// Start to end, which is the reading order.
    pub children: Children<N>,
}

/// The props of a `Group`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group<N> {
    /// What the group is called, from [`authored_name!`](crate::authored_name)
    /// or [`name_from_host`](crate::name_from_host). `None` makes it pure
    /// structure.
    pub name: Option<Name>,
    /// In reading order.
    pub children: Children<N>,
}

//! # The vector schema (UI96 section 10.1)
//!
//! | field        | meaning                                                  |
//! |--------------|----------------------------------------------------------|
//! | `schema`     | the format version, [`SCHEMA_VERSION`]                   |
//! | `vector`     | the name, `[a-z][a-z0-9_]*`                              |
//! | `profiles`   | where it applies: platform profiles, or `["all"]`        |
//! | `fixture`    | an app core and its start state, or a component and props|
//! | `steps`      | what is done, in order                                   |
//! | `expect`     | dispatched events, port calls, props, tree, transcript   |
//! | `realizable` | whether a real device can be driven through the steps    |
//! | `drive`      | `input`, `agent` or `both` (the default)                 |
//! | `origin`     | `profile`, or `escape #<issue>`                          |
//!
//! ## Closed vocabularies
//!
//! Roles, states, actions, lifecycle transitions and profile names are closed
//! sets. A misspelt one is a parse error, never a vector that quietly matches
//! nothing. Each set is one [`closed_set!`] table, so the Rust variant and its
//! spelling cannot drift apart.

use crate::JsonValue;

/// The only format version this crate reads.
pub const SCHEMA_VERSION: u64 = 1;

/// Declare a closed vocabulary: an enum, the spelling of each variant, and the
/// lookup from text back to variant.
macro_rules! closed_set {
    ($(#[$doc:meta])* $name:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
        #[allow(missing_docs)] // each variant is documented by its spelling
        pub enum $name { $($variant),+ }

        impl $name {
            /// Every member, in declaration order.
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            /// The spelling used in vector files.
            pub const fn text(self) -> &'static str {
                match self { $($name::$variant => $text),+ }
            }

            /// The member spelt exactly `text`, if there is one.
            pub fn from_text(text: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|item| item.text() == text)
            }
        }
    };
}

closed_set!(
    /// The initial platform profiles of UI96 section 6.2. `mosaic-platform-profiles`
    /// (brick 3) will own the tables behind these names.
    #[non_exhaustive]
    Profile {
        AndroidPhone => "android-phone",
        AndroidTablet => "android-tablet",
        IosPhone => "ios-phone",
        Ipados => "ipados",
        Macos => "macos",
        Windows => "windows",
        LinuxQt => "linux-qt",
        FlutterAndroidPhone => "flutter-android-phone",
        FlutterIosPhone => "flutter-ios-phone",
        FlutterMacos => "flutter-macos",
        FlutterWindows => "flutter-windows",
        FlutterLinux => "flutter-linux",
        WebDesktop => "web-desktop",
        WebMobile => "web-mobile",
        NativeLinux => "native-linux",
        NativeMacos => "native-macos",
        NativeWindows => "native-windows",
    }
);

closed_set!(
    /// The closed role set of UI96 section 5.1.
    #[non_exhaustive]
    Role {
        Button => "button",
        Link => "link",
        Text => "text",
        Heading => "heading",
        TextField => "textField",
        Checkbox => "checkbox",
        Radio => "radio",
        Switch => "switch",
        Slider => "slider",
        List => "list",
        ListItem => "listItem",
        Table => "table",
        Row => "row",
        Cell => "cell",
        Dialog => "dialog",
        Navigation => "navigation",
        Region => "region",
        Image => "image",
        Status => "status",
        Alert => "alert",
        Group => "group",
    }
);

closed_set!(
    /// Node states (UI96 section 5.1). `checked` has three values: absent
    /// (unchecked), `checked` and `mixed`.
    #[non_exhaustive]
    State {
        Disabled => "disabled",
        Selected => "selected",
        Expanded => "expanded",
        Checked => "checked",
        Mixed => "mixed",
        Busy => "busy",
        Invalid => "invalid",
        ReadOnly => "readOnly",
        Required => "required",
        Hidden => "hidden",
        Focused => "focused",
        Sensitive => "sensitive",
    }
);

closed_set!(
    /// The semantic actions of UI96 section 5.1.
    #[non_exhaustive]
    Action {
        Invoke => "invoke",
        SetValue => "setValue",
        Increment => "increment",
        Decrement => "decrement",
        Toggle => "toggle",
        Select => "select",
        Focus => "focus",
        ScrollIntoView => "scrollIntoView",
        Expand => "expand",
        Collapse => "collapse",
        Dismiss => "dismiss",
    }
);

closed_set!(
    /// Lifecycle transitions (UI96 section 7.2, `host-mosaic-lifecycle`).
    #[non_exhaustive]
    Lifecycle {
        Opened => "opened",
        Foregrounded => "foregrounded",
        Backgrounded => "backgrounded",
        CloseRequested => "closeRequested",
        Restored => "restored",
    }
);

closed_set!(
    /// One way of applying a vector's steps.
    DriveMode {
        Core => "core",
        Input => "input",
        Agent => "agent",
    }
);

/// The `drive` field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drive {
    /// Simulated pointer and keys only.
    Input,
    /// The agent surface only.
    Agent,
    /// Both, and the two results must agree. The default.
    Both,
}

impl Drive {
    /// Whether this setting asks for the user-facing `mode`.
    /// [`DriveMode::Core`] is not one a file can ask for: it follows from the
    /// vector's class, see [`Vector::class`].
    pub fn requires(self, mode: DriveMode) -> bool {
        matches!(
            (self, mode),
            (Drive::Both, DriveMode::Input | DriveMode::Agent)
                | (Drive::Input, DriveMode::Input)
                | (Drive::Agent, DriveMode::Agent)
        )
    }
}

/// Where a vector applies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Profiles {
    /// Every profile.
    All,
    /// Exactly these.
    Only(Vec<Profile>),
}

impl Profiles {
    /// Whether the vector applies to `profile`.
    pub fn includes(&self, profile: Profile) -> bool {
        match self {
            Profiles::All => true,
            Profiles::Only(list) => list.contains(&profile),
        }
    }
}

/// What is set up before the first step.
#[derive(Clone, Debug, PartialEq)]
pub enum Fixture {
    /// An application core, by identifier, and its start state. The identifier
    /// is a name for a driver to recognise. It is never used as a path.
    App {
        /// Identifier such as `mosaic-app-conformance/counter`.
        app: String,
        /// Start state: a JSON object the driver interprets.
        state: JsonValue,
    },
    /// A component and its props.
    Component {
        /// Component name, such as `ConfirmDialog`.
        component: String,
        /// Props: a JSON object.
        props: JsonValue,
    },
}

/// Which node an action is aimed at: by meaning, never by position (UI96
/// rule F16, "agents never use coordinates").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// The node's role.
    pub role: Role,
    /// The node's accessible name.
    pub name: String,
}

/// One thing done to the fixture.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Step {
    /// Deliver a semantic event to an app core.
    Event {
        /// Event name.
        name: String,
        /// Event payload (an empty object when the file gives none).
        payload: JsonValue,
    },
    /// Ask an element to do something. The input driver does it with a
    /// pointer or key; the agent driver asks the agent surface.
    Act {
        /// The element.
        target: Target,
        /// What it is asked to do.
        action: Action,
        /// The new value, present exactly when `action` is `setValue`.
        value: Option<JsonValue>,
    },
    /// Advance the fixture's virtual clock.
    Advance {
        /// Milliseconds.
        millis: u64,
    },
    /// The platform's back gesture or button.
    Back,
    /// A lifecycle transition.
    Lifecycle(Lifecycle),
}

/// One node of the semantic tree, as a vector describes it and as a driver
/// reports it.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// Role.
    pub role: Role,
    /// Accessible name, if the node has one.
    pub name: Option<String>,
    /// Typed value (string, number or boolean), if the node has one.
    pub value: Option<JsonValue>,
    /// States, sorted and without repeats.
    pub states: Vec<State>,
}

/// One assertion about the tree.
#[derive(Clone, Debug, PartialEq)]
pub enum TreeAssertion {
    /// Some node matches this one exactly: role, name, value and states. An
    /// omitted field means "the node has none", not "any".
    Present(Node),
    /// No node has this role (and this name, when one is given).
    Absent {
        /// Role.
        role: Role,
        /// Name to narrow by.
        name: Option<String>,
    },
}

/// An event that must have been dispatched.
#[derive(Clone, Debug, PartialEq)]
pub struct ExpectedEvent {
    /// Event name.
    pub name: String,
    /// Payload (an empty object when the file gives none).
    pub payload: JsonValue,
}

/// A call that must have been made on a port.
#[derive(Clone, Debug, PartialEq)]
pub struct PortCall {
    /// Port name.
    pub port: String,
    /// Operation name.
    pub operation: String,
    /// Arguments (`null` when the file gives none).
    pub args: JsonValue,
}

/// What must be true after the steps.
#[derive(Clone, Debug, PartialEq)]
pub struct Expect {
    /// Exactly these events, in this order.
    pub dispatched: Vec<ExpectedEvent>,
    /// Exactly these port calls, in this order.
    pub port_calls: Vec<PortCall>,
    /// The props, exactly, when given.
    pub props: Option<JsonValue>,
    /// Assertions about the semantic tree.
    pub tree: Vec<TreeAssertion>,
    /// The reader transcript (UI96 section 5.7), exactly, when given: one
    /// sentence per spoken element, in reading order.
    pub transcript: Option<Vec<String>>,
}

/// Why a vector exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Written from a platform profile.
    Profile,
    /// Written after a bug escaped to a device; the number is the issue's.
    Escape(u32),
}

/// One parsed vector.
#[derive(Clone, Debug, PartialEq)]
pub struct Vector {
    /// Name.
    pub name: String,
    /// Where it applies.
    pub profiles: Profiles,
    /// What is set up.
    pub fixture: Fixture,
    /// What is done.
    pub steps: Vec<Step>,
    /// What must be true.
    pub expect: Expect,
    /// Whether a real device can run it.
    pub realizable: bool,
    /// How the steps are applied.
    pub drive: Drive,
    /// Why it exists.
    pub origin: Origin,
}

/// What a vector can be evidence of. It follows from the steps and the
/// fixture, never from anything the file claims.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// About an app core's logic. Runs in [`DriveMode::Core`] only, and is
    /// never coverage of input or of an agent.
    Core,
    /// About a user interface. Runs through input and the agent surface.
    Ui,
}

impl Vector {
    /// The vector's class.
    ///
    /// | steps include            | class                                   |
    /// |--------------------------|-----------------------------------------|
    /// | `act` or `back`          | `Ui`                                    |
    /// | `event`                  | `Core`                                  |
    /// | neither (or none at all) | `Ui` for a component, `Core` for an app |
    ///
    /// The parser refuses a vector with both kinds. One built in code counts as
    /// `Ui` here, and the runner refuses it as `NotLive(MixedClasses)`.
    pub fn class(&self) -> Class {
        let has = |wanted: fn(&Step) -> bool| self.steps.iter().any(wanted);
        if has(Step::needs_ui) {
            Class::Ui
        } else if has(Step::needs_core) || matches!(self.fixture, Fixture::App { .. }) {
            Class::Core
        } else {
            Class::Ui
        }
    }

    /// The index of the first step that makes this vector a mixture of the two
    /// kinds, if it is one. The parser and the runner both use this check.
    pub(crate) fn mixed_at(&self) -> Option<usize> {
        let core = self.steps.iter().position(Step::needs_core)?;
        let ui = self.steps.iter().position(Step::needs_ui)?;
        Some(core.max(ui))
    }

    /// Whether this vector must be run in `mode`.
    ///
    /// A core vector needs `core` and nothing else. A UI vector needs what its
    /// `drive` field says (both, unless it says otherwise) and never `core`.
    pub fn requires(&self, mode: DriveMode) -> bool {
        match self.class() {
            Class::Core => mode == DriveMode::Core,
            Class::Ui => self.drive.requires(mode),
        }
    }
}

impl Step {
    /// Only a user interface can do this.
    pub(crate) fn needs_ui(&self) -> bool {
        matches!(self, Step::Act { .. } | Step::Back)
    }

    /// Only an app core can be given this.
    pub(crate) fn needs_core(&self) -> bool {
        matches!(self, Step::Event { .. })
    }
}

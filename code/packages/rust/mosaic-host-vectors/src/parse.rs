//! # The bounded vector parser
//!
//! A vector file is untrusted: people commit them from what they saw a device
//! do, and a fork's pull request can carry any bytes at all. So parsing is
//! fail-closed and bounded at every step.
//!
//! ```text
//!   size ──▶ UTF-8 ──▶ JSON (depth limited) ──▶ strings and duplicates ──▶ schema
//! ```
//!
//! | budget                | limit            | stops                    |
//! |-----------------------|------------------|--------------------------|
//! | [`MAX_BYTES`]         | 64 KiB           | memory and time          |
//! | [`MAX_DEPTH`]         | 16 containers    | recursion on the stack   |
//! | [`MAX_STRING`]        | 1024 bytes       | huge names and values    |
//! | [`MAX_STEPS`]         | 64               | unbounded run time       |
//! | [`MAX_ITEMS`]         | 64 per list      | unbounded comparisons    |
//!
//! ## Errors never repeat the input
//!
//! A [`ParseError`] is a closed [`ErrorKind`] plus a path made only of field
//! names this module wrote and list indices. An unknown key is reported by its
//! position, not its text. So an error cannot carry a terminal escape, a fake
//! log line or a secret out of the file (CWE-117, CWE-150, CWE-532).

use std::collections::BTreeSet;
use std::fmt;

use coding_adventures_bounded_json::{parse_with_depth_limit, JsonErrorKind};

use crate::schema::*;
use crate::{JsonNumber, JsonValue};
use mosaic_semantics::NAME_MAX_BYTES;

/// Largest accepted vector file, in bytes.
pub const MAX_BYTES: usize = 64 * 1024;
/// Deepest accepted nesting of arrays and objects.
pub const MAX_DEPTH: usize = 16;
/// Longest accepted string or object key, in bytes.
pub const MAX_STRING: usize = 1024;
/// The most a reader adds after a name: the longest role words and every
/// state at once. `mosaic-a11y-check` states the same number as
/// `MAX_SUFFIX_BYTES`, and `mosaic-kit-fake`'s tests hold the two together.
pub const TRANSCRIPT_SUFFIX_BYTES: usize = 96;
/// Longest line of `expect.transcript`, in bytes: a longest name and what a
/// reader adds to it. It is the one string allowed past [`MAX_STRING`].
pub const MAX_TRANSCRIPT_LINE: usize = NAME_MAX_BYTES + TRANSCRIPT_SUFFIX_BYTES;
/// Most steps in one vector.
pub const MAX_STEPS: usize = 64;
/// Most entries in any other list of the schema.
pub const MAX_ITEMS: usize = 64;
/// Longest accepted virtual clock advance: one hundred years of milliseconds.
pub const MAX_ADVANCE_MILLIS: u64 = 100 * 366 * 24 * 60 * 60 * 1000;

/// What was wrong. Closed, and carries no input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorKind {
    /// The file is larger than [`MAX_BYTES`].
    TooLarge,
    /// The file is not UTF-8.
    NotUtf8,
    /// The text is not acceptable JSON; the byte offset is where it stopped.
    Json(JsonErrorKind, usize),
    /// A string or key is longer than [`MAX_STRING`].
    StringTooLong,
    /// An object has the same key twice.
    DuplicateKey,
    /// A value has the wrong JSON type.
    WrongType,
    /// A required field is missing.
    Missing,
    /// A field the schema does not have.
    UnknownField,
    /// A name or identifier does not have the required spelling.
    BadName,
    /// A word outside its closed vocabulary.
    UnknownWord,
    /// A list is longer than its budget.
    TooMany,
    /// A list that must not be empty is empty.
    Empty,
    /// A list entry repeats an earlier one.
    Repeated,
    /// A number is outside its range.
    OutOfRange,
    /// A combination of fields that contradicts itself.
    Contradiction,
    /// A user-interface vector whose only positive expectation is a
    /// transcript. A line says what is heard, not what an element is: text
    /// named "Save, button" sounds like a button. Assert the node too.
    TranscriptOnly,
    /// A user-interface vector the agent runs, with no `act` step and no
    /// `expect.snapshot`. The agent would neither do nor see anything, and its
    /// pass would be read as evidence about the agent surface.
    AgentUnobserved,
    /// Steps for an app core (`event`) mixed with steps for a user interface
    /// (`act`, `back`). The path names the first step of the second kind.
    MixedClasses,
    /// A format version this crate does not read.
    UnknownVersion,
}

/// A parse failure: what, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    /// What was wrong.
    pub kind: ErrorKind,
    /// Where, as a path such as `$.steps[3].act.role`.
    pub path: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid vector at {}: {:?}", self.path, self.kind)
    }
}

impl std::error::Error for ParseError {}

fn fail<T>(path: &str, kind: ErrorKind) -> Result<T, ParseError> {
    Err(ParseError {
        kind,
        path: path.to_string(),
    })
}

/// Parse one vector from the bytes of a file.
///
/// The caller does the reading. This function never touches a file.
pub fn parse(bytes: &[u8]) -> Result<Vector, ParseError> {
    if bytes.len() > MAX_BYTES {
        return fail("$", ErrorKind::TooLarge);
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return fail("$", ErrorKind::NotUtf8);
    };
    let value = match parse_with_depth_limit(text, MAX_DEPTH) {
        Ok(value) => value,
        Err(error) => return fail("$", ErrorKind::Json(error.kind(), error.offset())),
    };
    check_document(&value, Place::Root)?;
    vector(&value)
}

/// Where [`check_document`] is, as far as string budgets care.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    /// The whole document.
    Root,
    /// The `expect` object.
    Expect,
    /// The `expect.transcript` list.
    Transcript,
    /// One entry of that list.
    Line,
    /// Anywhere else.
    Other,
}

impl Place {
    fn string_budget(self) -> usize {
        if self == Place::Line {
            MAX_TRANSCRIPT_LINE
        } else {
            MAX_STRING
        }
    }

    fn member(self, key: &str) -> Place {
        match (self, key) {
            (Place::Root, "expect") => Place::Expect,
            (Place::Expect, "transcript") => Place::Transcript,
            _ => Place::Other,
        }
    }
}

/// Walk the whole document once for the two rules that apply everywhere,
/// including inside free-form payloads: bounded strings and unique keys.
/// Recursion is bounded because the parser already limited the depth.
fn check_document(value: &JsonValue, place: Place) -> Result<(), ParseError> {
    match value {
        JsonValue::String(text) if text.len() > place.string_budget() => {
            fail("$", ErrorKind::StringTooLong)
        }
        JsonValue::Array(items) => {
            let inside = if place == Place::Transcript {
                Place::Line
            } else {
                Place::Other
            };
            items
                .iter()
                .try_for_each(|item| check_document(item, inside))
        }
        JsonValue::Object(members) => {
            let mut seen = BTreeSet::new();
            for (key, member) in members {
                if key.len() > MAX_STRING {
                    return fail("$", ErrorKind::StringTooLong);
                }
                if !seen.insert(key.as_str()) {
                    return fail("$", ErrorKind::DuplicateKey);
                }
                check_document(member, place.member(key))?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

// --- Small typed readers ------------------------------------------------------

/// The members of an object whose keys must all be in `allowed`.
struct Object<'a> {
    members: &'a [(String, JsonValue)],
    path: String,
}

impl<'a> Object<'a> {
    fn new(value: &'a JsonValue, path: &str, allowed: &[&str]) -> Result<Self, ParseError> {
        let members = object_members(value, path)?;
        for (index, (key, _)) in members.iter().enumerate() {
            if !allowed.contains(&key.as_str()) {
                // The position, not the key: the key is untrusted text.
                return fail(&format!("{path}.#{index}"), ErrorKind::UnknownField);
            }
        }
        Ok(Self {
            members,
            path: path.to_string(),
        })
    }

    fn get(&self, key: &str) -> Option<&'a JsonValue> {
        self.members
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    fn path_of(&self, key: &str) -> String {
        format!("{}.{key}", self.path)
    }

    fn need(&self, key: &str) -> Result<&'a JsonValue, ParseError> {
        match self.get(key) {
            Some(value) => Ok(value),
            None => fail(&self.path_of(key), ErrorKind::Missing),
        }
    }

    fn string(&self, key: &str) -> Result<&'a str, ParseError> {
        string(self.need(key)?, &self.path_of(key))
    }

    /// A required string with a checked spelling.
    fn name(&self, key: &str, rule: fn(&str) -> bool) -> Result<String, ParseError> {
        let text = self.string(key)?;
        if !rule(text) {
            return fail(&self.path_of(key), ErrorKind::BadName);
        }
        Ok(text.to_string())
    }

    /// A required word from a closed vocabulary.
    fn word<T>(&self, key: &str, lookup: fn(&str) -> Option<T>) -> Result<T, ParseError> {
        word(self.need(key)?, &self.path_of(key), lookup)
    }

    fn list(&self, key: &str, max: usize) -> Result<&'a [JsonValue], ParseError> {
        list(self.need(key)?, &self.path_of(key), max)
    }
}

fn object_members<'a>(
    value: &'a JsonValue,
    path: &str,
) -> Result<&'a [(String, JsonValue)], ParseError> {
    match value {
        JsonValue::Object(members) => Ok(members),
        _ => fail(path, ErrorKind::WrongType),
    }
}

/// A free-form object (props, state, payload): any keys, but an object.
fn any_object(value: &JsonValue, path: &str) -> Result<JsonValue, ParseError> {
    object_members(value, path)?;
    Ok(value.clone())
}

fn string<'a>(value: &'a JsonValue, path: &str) -> Result<&'a str, ParseError> {
    match value {
        JsonValue::String(text) => Ok(text),
        _ => fail(path, ErrorKind::WrongType),
    }
}

fn word<T>(value: &JsonValue, path: &str, lookup: fn(&str) -> Option<T>) -> Result<T, ParseError> {
    match lookup(string(value, path)?) {
        Some(item) => Ok(item),
        None => fail(path, ErrorKind::UnknownWord),
    }
}

fn list<'a>(value: &'a JsonValue, path: &str, max: usize) -> Result<&'a [JsonValue], ParseError> {
    match value {
        JsonValue::Array(items) if items.len() > max => fail(path, ErrorKind::TooMany),
        JsonValue::Array(items) => Ok(items),
        _ => fail(path, ErrorKind::WrongType),
    }
}

/// Parse every entry of a list, giving each its indexed path.
fn each<T>(
    items: &[JsonValue],
    path: &str,
    read: fn(&JsonValue, &str) -> Result<T, ParseError>,
) -> Result<Vec<T>, ParseError> {
    items
        .iter()
        .enumerate()
        .map(|(index, item)| read(item, &format!("{path}[{index}]")))
        .collect()
}

// --- Spelling rules -----------------------------------------------------------

/// `first` must accept the first byte and `rest` every later one.
fn spelled(text: &str, max: usize, first: fn(u8) -> bool, rest: fn(u8) -> bool) -> bool {
    match text.as_bytes() {
        [head, tail @ ..] => text.len() <= max && first(*head) && tail.iter().all(|&b| rest(b)),
        [] => false,
    }
}

fn vector_name(text: &str) -> bool {
    spelled(
        text,
        64,
        |b| b.is_ascii_lowercase(),
        |b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_',
    )
}

fn app_id(text: &str) -> bool {
    spelled(
        text,
        128,
        |b| b.is_ascii_lowercase(),
        |b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_/".contains(&b),
    )
}

fn component_name(text: &str) -> bool {
    spelled(
        text,
        64,
        |b| b.is_ascii_uppercase(),
        |b| b.is_ascii_alphanumeric(),
    )
}

/// An accessible name is what a person hears and what an agent is shown when
/// it chooses a target. The rule is the semantic tree's own
/// (`mosaic_semantics::check_accessible_name`): a vector and the tree it
/// describes cannot disagree about what a name is.
fn accessible_name(text: &str) -> bool {
    mosaic_semantics::check_accessible_name(text).is_ok()
}

fn identifier(text: &str) -> bool {
    spelled(
        text,
        64,
        |b| b.is_ascii_alphabetic(),
        |b| b.is_ascii_alphanumeric() || b"-_.".contains(&b),
    )
}

// --- The schema ---------------------------------------------------------------

/// Check the version before anything else, so that a file from a later format
/// is reported as that, and not as whatever its new fields look like.
fn version(value: &JsonValue) -> Result<(), ParseError> {
    let members = object_members(value, "$")?;
    match members.iter().find(|(key, _)| key == "schema") {
        None => fail("$.schema", ErrorKind::Missing),
        Some((_, JsonValue::Number(JsonNumber::Integer(found))))
            if u64::try_from(*found) == Ok(SCHEMA_VERSION) =>
        {
            Ok(())
        }
        Some((_, JsonValue::Number(_))) => fail("$.schema", ErrorKind::UnknownVersion),
        Some(_) => fail("$.schema", ErrorKind::WrongType),
    }
}

fn vector(value: &JsonValue) -> Result<Vector, ParseError> {
    version(value)?;
    let top = Object::new(
        value,
        "$",
        &[
            "schema",
            "vector",
            "profiles",
            "fixture",
            "steps",
            "expect",
            "realizable",
            "drive",
            "grant",
            "origin",
        ],
    )?;
    let drive = match top.get("drive") {
        None => Drive::Both,
        Some(value) => word(value, "$.drive", |text| match text {
            "input" => Some(Drive::Input),
            "agent" => Some(Drive::Agent),
            "both" => Some(Drive::Both),
            _ => None,
        })?,
    };
    let realizable = match top.need("realizable")? {
        JsonValue::Bool(flag) => *flag,
        _ => return fail("$.realizable", ErrorKind::WrongType),
    };
    let fixture = fixture(top.need("fixture")?)?;
    let steps = each(top.list("steps", MAX_STEPS)?, "$.steps", step)?;
    // An event is delivered to an app core; a component has none.
    if matches!(fixture, Fixture::Component { .. }) {
        if let Some(index) = steps.iter().position(|s| matches!(s, Step::Event { .. })) {
            return fail(&format!("$.steps[{index}]"), ErrorKind::Contradiction);
        }
    }
    let grant_value = top.get("grant");
    let vector = Vector {
        name: top.name("vector", vector_name)?,
        profiles: profiles(top.list("profiles", MAX_ITEMS)?)?,
        fixture,
        steps,
        expect: expect(top.need("expect")?)?,
        realizable,
        drive,
        grant: match grant_value {
            Some(value) => grant(value)?,
            None => VectorGrant::default(),
        },
        origin: origin(top.string("origin")?)?,
    };
    if let Some(second) = vector.mixed_at() {
        return fail(&format!("$.steps[{second}]"), ErrorKind::MixedClasses);
    }
    // `drive` chooses between input and the agent, so on a core vector it
    // could only be read as coverage the vector does not give.
    if vector.class() == Class::Core && vector.drive != Drive::Both {
        return fail("$.drive", ErrorKind::Contradiction);
    }
    // A grant or a snapshot says something about the agent run, so without one
    // it would be read as evidence that does not exist.
    if !vector.requires(DriveMode::Agent) {
        if grant_value.is_some() {
            return fail("$.grant", ErrorKind::Contradiction);
        }
        if vector.expect.snapshot.is_some() {
            return fail("$.expect.snapshot", ErrorKind::Contradiction);
        }
    }
    if vector.class() == Class::Ui && only_a_transcript(&vector.expect) {
        return fail("$.expect.transcript", ErrorKind::TranscriptOnly);
    }
    let acts = vector.steps.iter().any(|s| matches!(s, Step::Act { .. }));
    if vector.class() == Class::Ui
        && vector.requires(DriveMode::Agent)
        && !acts
        && vector.expect.snapshot.is_none()
    {
        return fail("$.expect.snapshot", ErrorKind::AgentUnobserved);
    }
    Ok(vector)
}

/// Whether a transcript is the only thing these expectations positively claim.
fn only_a_transcript(expect: &Expect) -> bool {
    let present = expect
        .tree
        .iter()
        .any(|a| matches!(a, TreeAssertion::Present(_)));
    expect.dispatched.is_empty()
        && expect.port_calls.is_empty()
        && expect.props.is_none()
        && !present
        && expect.transcript.as_ref().is_some_and(|t| !t.is_empty())
}

fn profiles(items: &[JsonValue]) -> Result<Profiles, ParseError> {
    if items.is_empty() {
        return fail("$.profiles", ErrorKind::Empty);
    }
    if let [JsonValue::String(only)] = items {
        if only == "all" {
            return Ok(Profiles::All);
        }
    }
    // "all" mixed with names is an unknown word here, so it is refused.
    let list = each(items, "$.profiles", |item, path| {
        word(item, path, Profile::from_text)
    })?;
    let unique: BTreeSet<Profile> = list.iter().copied().collect();
    if unique.len() != list.len() {
        return fail("$.profiles", ErrorKind::Repeated);
    }
    Ok(Profiles::Only(list))
}

fn fixture(value: &JsonValue) -> Result<Fixture, ParseError> {
    let path = "$.fixture";
    let members = object_members(value, path)?;
    if members.iter().any(|(key, _)| key == "app") {
        let object = Object::new(value, path, &["app", "state"])?;
        Ok(Fixture::App {
            app: object.name("app", app_id)?,
            state: any_object(object.need("state")?, "$.fixture.state")?,
        })
    } else {
        let object = Object::new(value, path, &["component", "props"])?;
        Ok(Fixture::Component {
            component: object.name("component", component_name)?,
            props: any_object(object.need("props")?, "$.fixture.props")?,
        })
    }
}

/// A step is an object with exactly one key, which names its kind.
fn step(value: &JsonValue, path: &str) -> Result<Step, ParseError> {
    let object = Object::new(
        value,
        path,
        &["event", "act", "remove", "advance", "back", "lifecycle"],
    )?;
    let [(kind, body)] = object.members else {
        return fail(path, ErrorKind::Contradiction);
    };
    let inner = object.path_of(kind);
    match kind.as_str() {
        "event" => {
            let event = expected_event(body, &inner)?;
            Ok(Step::Event {
                name: event.name,
                payload: event.payload,
            })
        }
        "act" => act(body, &inner),
        "remove" => {
            let remove = Object::new(body, &inner, &["role", "name"])?;
            Ok(Step::Remove {
                target: target(&remove)?,
            })
        }
        "advance" => {
            let advance = Object::new(body, &inner, &["millis"])?;
            let path = advance.path_of("millis");
            match advance.need("millis")? {
                JsonValue::Number(JsonNumber::Integer(millis)) => match u64::try_from(*millis) {
                    Ok(millis) if millis <= MAX_ADVANCE_MILLIS => Ok(Step::Advance { millis }),
                    _ => fail(&path, ErrorKind::OutOfRange),
                },
                JsonValue::Number(JsonNumber::UInteger(_)) => fail(&path, ErrorKind::OutOfRange),
                _ => fail(&path, ErrorKind::WrongType),
            }
        }
        "back" => {
            Object::new(body, &inner, &[])?;
            Ok(Step::Back)
        }
        // `Object::new` allowed only the six kinds, so this is `lifecycle`.
        _ => Ok(Step::Lifecycle(word(body, &inner, Lifecycle::from_text)?)),
    }
}

fn act(value: &JsonValue, path: &str) -> Result<Step, ParseError> {
    let object = Object::new(value, path, &["role", "name", "action", "value", "outcome"])?;
    let action = object.word("action", Action::from_text)?;
    let new_value = match object.get("value") {
        Some(value) => Some(scalar(value, &object.path_of("value"))?),
        None => None,
    };
    if new_value.is_some() != (action == Action::SetValue) {
        return fail(&object.path_of("value"), ErrorKind::Contradiction);
    }
    Ok(Step::Act {
        target: target(&object)?,
        action,
        value: new_value,
        outcome: match object.get("outcome") {
            Some(_) => object.word("outcome", StepOutcome::from_text)?,
            None => StepOutcome::Done,
        },
    })
}

fn target(object: &Object<'_>) -> Result<Target, ParseError> {
    Ok(Target {
        role: object.word("role", Role::from_text)?,
        name: object.name("name", accessible_name)?,
    })
}

/// A list of words from a closed vocabulary, none twice.
fn words<T: Ord + Copy>(
    object: &Object<'_>,
    key: &str,
    lookup: fn(&str) -> Option<T>,
) -> Result<Vec<T>, ParseError> {
    let path = object.path_of(key);
    let items = object.list(key, MAX_ITEMS)?;
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let at = format!("{path}[{index}]");
        let found = word(item, &at, lookup)?;
        if !seen.insert(found) {
            return fail(&at, ErrorKind::Repeated);
        }
        out.push(found);
    }
    Ok(out)
}

/// What is left out keeps its value from [`VectorGrant::default`].
fn grant(value: &JsonValue) -> Result<VectorGrant, ParseError> {
    let object = Object::new(value, "$.grant", &["text", "actions", "maxRisk", "acts"])?;
    let mut grant = VectorGrant::default();
    if object.get("text").is_some() {
        grant.text = words(&object, "text", TextClass::from_text)?;
    }
    if object.get("actions").is_some() {
        grant.actions = words(&object, "actions", Action::from_text)?;
    }
    if object.get("maxRisk").is_some() {
        grant.max_risk = object.word("maxRisk", Risk::from_text)?;
    }
    if let Some(acts) = object.get("acts") {
        let path = object.path_of("acts");
        grant.acts = match acts {
            JsonValue::Number(JsonNumber::Integer(acts)) => match u32::try_from(*acts) {
                Ok(acts) if acts as usize <= MAX_STEPS => acts,
                _ => return fail(&path, ErrorKind::OutOfRange),
            },
            JsonValue::Number(JsonNumber::UInteger(_)) => {
                return fail(&path, ErrorKind::OutOfRange)
            }
            _ => return fail(&path, ErrorKind::WrongType),
        };
    }
    Ok(grant)
}

/// A typed node value: text, number or toggle.
fn scalar(value: &JsonValue, path: &str) -> Result<JsonValue, ParseError> {
    match value {
        JsonValue::String(_) | JsonValue::Number(_) | JsonValue::Bool(_) => Ok(value.clone()),
        _ => fail(path, ErrorKind::WrongType),
    }
}

fn expected_event(value: &JsonValue, path: &str) -> Result<ExpectedEvent, ParseError> {
    let object = Object::new(value, path, &["name", "payload"])?;
    let payload = match object.get("payload") {
        Some(value) => any_object(value, &object.path_of("payload"))?,
        None => JsonValue::Object(Vec::new()),
    };
    Ok(ExpectedEvent {
        name: object.name("name", identifier)?,
        payload,
    })
}

fn port_call(value: &JsonValue, path: &str) -> Result<PortCall, ParseError> {
    let object = Object::new(value, path, &["port", "operation", "args"])?;
    Ok(PortCall {
        port: object.name("port", identifier)?,
        operation: object.name("operation", identifier)?,
        args: object.get("args").cloned().unwrap_or(JsonValue::Null),
    })
}

fn tree_assertion(value: &JsonValue, path: &str) -> Result<TreeAssertion, ParseError> {
    let object = Object::new(value, path, &["present", "absent"])?;
    let [(kind, body)] = object.members else {
        return fail(path, ErrorKind::Contradiction);
    };
    let inner = object.path_of(kind);
    if kind == "present" {
        return Ok(TreeAssertion::Present(node(body, &inner)?));
    }
    let absent = Object::new(body, &inner, &["role", "name"])?;
    Ok(TreeAssertion::Absent {
        role: absent.word("role", Role::from_text)?,
        name: optional_name(&absent)?,
    })
}

fn optional_name(object: &Object<'_>) -> Result<Option<String>, ParseError> {
    match object.get("name") {
        Some(_) => object.name("name", accessible_name).map(Some),
        None => Ok(None),
    }
}

fn node(value: &JsonValue, path: &str) -> Result<Node, ParseError> {
    let object = Object::new(value, path, &["role", "name", "value", "states"])?;
    let states = node_states(&object)?;
    let value = match object.get("value") {
        Some(value) => Some(scalar(value, &object.path_of("value"))?),
        None => None,
    };
    // UI96 section 5.5: a sensitive value is absent, so a vector may not
    // hold one.
    if value.is_some() && states.contains(&State::Sensitive) {
        return fail(&object.path_of("value"), ErrorKind::Contradiction);
    }
    Ok(Node {
        role: object.word("role", Role::from_text)?,
        name: optional_name(&object)?,
        value,
        states,
    })
}

/// The `states` of a node: sorted, none twice.
fn node_states(object: &Object<'_>) -> Result<Vec<State>, ParseError> {
    let mut states = match object.get("states") {
        None => Vec::new(),
        Some(_) => each(
            object.list("states", MAX_ITEMS)?,
            &object.path_of("states"),
            |item, path| word(item, path, State::from_text),
        )?,
    };
    states.sort();
    if states.windows(2).any(|pair| pair[0] == pair[1]) {
        return fail(&object.path_of("states"), ErrorKind::Repeated);
    }
    Ok(states)
}

/// One node of an agent's snapshot. A name is either shown or withheld.
fn snapshot_node(value: &JsonValue, path: &str) -> Result<SnapshotNode, ParseError> {
    let object = Object::new(value, path, &["role", "name", "withheld", "states"])?;
    let withheld = match object.get("withheld") {
        None => false,
        Some(JsonValue::Bool(true)) if object.get("name").is_none() => true,
        Some(JsonValue::Bool(_)) => {
            return fail(&object.path_of("withheld"), ErrorKind::Contradiction)
        }
        Some(_) => return fail(&object.path_of("withheld"), ErrorKind::WrongType),
    };
    Ok(SnapshotNode {
        role: object.word("role", Role::from_text)?,
        name: optional_name(&object)?,
        withheld,
        states: node_states(&object)?,
    })
}

fn expect(value: &JsonValue) -> Result<Expect, ParseError> {
    let object = Object::new(
        value,
        "$.expect",
        &[
            "dispatched",
            "portCalls",
            "props",
            "tree",
            "transcript",
            "snapshot",
        ],
    )?;
    // `dispatched` and `portCalls` are required, so that forgetting to say
    // what should happen cannot turn into "anything may happen".
    let dispatched = each(
        object.list("dispatched", MAX_ITEMS)?,
        "$.expect.dispatched",
        expected_event,
    )?;
    let port_calls = each(
        object.list("portCalls", MAX_ITEMS)?,
        "$.expect.portCalls",
        port_call,
    )?;
    let props = match object.get("props") {
        Some(value) => Some(any_object(value, "$.expect.props")?),
        None => None,
    };
    let tree = match object.get("tree") {
        None => Vec::new(),
        Some(_) => each(
            object.list("tree", MAX_ITEMS)?,
            "$.expect.tree",
            tree_assertion,
        )?,
    };
    let transcript = match object.get("transcript") {
        None => None,
        Some(_) => Some(each(
            object.list("transcript", MAX_ITEMS)?,
            "$.expect.transcript",
            spoken_line,
        )?),
    };
    let snapshot = match object.get("snapshot") {
        None => None,
        Some(_) => Some(each(
            object.list("snapshot", MAX_ITEMS)?,
            "$.expect.snapshot",
            snapshot_node,
        )?),
    };
    // A snapshot is not counted as something positive: an input run never
    // compares it.
    // A vector that expects nothing would pass a driver that does nothing, and
    // so would one that only says what is not there.
    let present = tree.iter().any(|a| matches!(a, TreeAssertion::Present(_)));
    let spoken = transcript.as_ref().is_some_and(|lines| !lines.is_empty());
    if dispatched.is_empty() && port_calls.is_empty() && props.is_none() && !present && !spoken {
        return fail("$.expect", ErrorKind::Empty);
    }
    Ok(Expect {
        dispatched,
        port_calls,
        props,
        tree,
        transcript,
        snapshot,
    })
}

/// One sentence of a reader transcript. It is what a person would hear, so it
/// is held to the name rule's characters: nothing hidden can ride in an
/// expectation. Only the length cap differs, since a line is a name and more.
fn spoken_line(value: &JsonValue, path: &str) -> Result<String, ParseError> {
    let text = string(value, path)?;
    if mosaic_semantics::check_spoken_line(text, MAX_TRANSCRIPT_LINE).is_err() {
        return fail(path, ErrorKind::BadName);
    }
    Ok(text.to_string())
}

/// `profile`, or `escape #<n>` with `n` from 1 to `u32::MAX`, written without
/// signs or leading zeros.
fn origin(text: &str) -> Result<Origin, ParseError> {
    if text == "profile" {
        return Ok(Origin::Profile);
    }
    let Some(digits) = text.strip_prefix("escape #") else {
        return fail("$.origin", ErrorKind::UnknownWord);
    };
    let canonical = !digits.is_empty()
        && !digits.starts_with('0')
        && digits.bytes().all(|b| b.is_ascii_digit());
    match digits.parse::<u32>() {
        Ok(issue) if canonical => Ok(Origin::Escape(issue)),
        _ => fail("$.origin", ErrorKind::OutOfRange),
    }
}

//! Fail-closed parser for D18 Level 1 `SKILL.md` agents.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use chief_of_staff_agent_manifest::valid_net_target;
pub use chief_of_staff_agent_manifest::{
    AgentManifest, Capability, ChannelAccess, MANIFEST_VERSION, MAX_ALLOWED_TOOLS,
    MAX_TOOL_CAPABILITIES,
};
use document_ast::{BlockNode, InlineNode, ListChildNode};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Display, Formatter};

/// Complete parsed Level 1 skill and its derived runtime plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedSkill {
    /// Display title from the document H1.
    pub title: String,
    /// Original instructions after optional frontmatter removal.
    pub instructions: String,
    /// Generated typed agent manifest.
    pub manifest: AgentManifest,
    /// Sorted and deduplicated Deno permission arguments. `--allow-net` names
    /// only the `net:connect` targets, each an exact `name:port`.
    ///
    /// A `~/` path is accepted and is in the manifest, but gets no flag,
    /// because Deno does not expand `~`. A launcher that wants to grant it
    /// must:
    ///
    /// 1. require a non-empty, absolute operator home, and expand `~` from it,
    ///    never from a value the agent or the skill can set;
    /// 2. then re-validate the result: refuse a comma in the expanded path,
    ///    which would split Deno's list, and refuse a home of `/`, which would
    ///    grant the whole disk;
    /// 3. re-run the `/proc`, `/sys`, `/dev`, `/.vol`, `/.nofollow` and
    ///    `/.resolve` refusal on each expanded path;
    /// 4. re-run the write-over-program check, including its ASCII
    ///    case-insensitive comparison and its refusal of non-ASCII write paths.
    ///    The parser cannot see that `fs:write:~/bin` holds
    ///    `proc:exec:/home/alice/bin/tool`, so it accepts that pair.
    ///
    /// `--allow-run` trusts the program with more than its name suggests: the
    /// skill chooses the child's arguments, working directory and environment
    /// (the `env` option of `Deno.Command`). Refusing `env:read` beside
    /// `proc:exec` therefore does not stop a skill from steering its child.
    /// Granting `proc:exec` means trusting that program with skill-chosen input.
    pub deno_permissions: Vec<String>,
}

/// Stable classes of invalid `SKILL.md` input.
///
/// More classes may be added, so a `match` needs a wildcard arm.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SkillParseError {
    /// Frontmatter opened but did not close.
    UnterminatedFrontmatter,
    /// A frontmatter line was not one supported key-value pair.
    InvalidFrontmatter(String),
    /// A frontmatter key appeared more than once.
    DuplicateFrontmatterKey(String),
    /// A frontmatter key is not in the bounded Level 1 contract.
    UnknownFrontmatterKey(String),
    /// No non-empty H1 title was present.
    MissingTitle,
    /// More than one non-empty H1 title was present.
    MultipleTitles,
    /// The H1 title holds a control character, or a character that hides or
    /// reorders text: a bidi mark, embedding, override or isolate, U+200B,
    /// U+2060, U+FEFF or a tag character.
    InvalidTitle,
    /// The inferred or explicit agent identifier is invalid.
    InvalidAgent,
    /// The inferred or explicit description violates schema bounds, or holds a
    /// character refused in prose.
    InvalidDescription,
    /// The privilege tier is not zero through three.
    InvalidPrivilegeTier,
    /// The restart policy is not one of the schema values.
    InvalidRestartPolicy,
    /// A channel identifier is invalid or is both read and written.
    InvalidChannel(String),
    /// A per-channel message-schema version declaration is malformed or incomplete.
    InvalidMessageSchemaVersion(String),
    /// The required capability section is absent.
    MissingCapabilitiesSection,
    /// The capability section has no list.
    MissingCapabilitiesList,
    /// Capability declarations were split across repeated sections or lists.
    AmbiguousCapabilitiesSection,
    /// A capability bullet is malformed or outside the taxonomy.
    InvalidCapability(String),
    /// A well-formed capability that a skill cannot be granted, because no
    /// Deno flag expresses it without granting more: `net:listen`,
    /// `proc:fork`, `proc:signal`, `env:write`, `fs:list`, `fs:create`,
    /// `fs:delete` and every `ffi` action.
    UnsupportedCapability(String),
    /// The required tool section is absent.
    MissingToolsSection,
    /// The tool section has no list.
    MissingToolsList,
    /// The tool section appears more than once, or holds more than one list.
    AmbiguousToolsSection,
    /// A tool bullet is not a namespaced D18D tool identifier.
    InvalidTool(String),
    /// The required tool-capability section is absent.
    MissingToolCapabilitiesSection,
    /// The tool-capability section has no list.
    MissingToolCapabilitiesList,
    /// The tool-capability section appears more than once.
    AmbiguousToolCapabilitiesSection,
    /// A tool-capability bullet is malformed.
    InvalidToolCapability(String),
    /// The same tool capability was declared more than once.
    DuplicateToolCapability(String),
    /// The same tool was declared more than once.
    DuplicateTool(String),
    /// The same capability was declared more than once.
    DuplicateCapability(String),
    /// Two capabilities that are acceptable alone but not in one skill.
    ConflictingCapabilities {
        /// The capability that cannot be granted, as `category:action:target`.
        refused: String,
        /// The capability it conflicts with.
        other: String,
        /// Why the two cannot be held together.
        reason: &'static str,
    },
}

impl Display for SkillParseError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnterminatedFrontmatter => {
                formatter.write_str("unterminated SKILL.md frontmatter")
            }
            Self::InvalidFrontmatter(value) => {
                write!(formatter, "invalid SKILL.md frontmatter: {value}")
            }
            Self::DuplicateFrontmatterKey(value) => {
                write!(formatter, "duplicate SKILL.md frontmatter key: {value}")
            }
            Self::UnknownFrontmatterKey(value) => {
                write!(formatter, "unknown SKILL.md frontmatter key: {value}")
            }
            Self::MissingTitle => formatter.write_str("SKILL.md requires one H1 title"),
            Self::MultipleTitles => formatter.write_str("SKILL.md allows only one H1 title"),
            Self::InvalidTitle => formatter
                .write_str("SKILL.md title must not hold control or text-hiding characters"),
            Self::InvalidAgent => formatter.write_str("SKILL.md agent identifier is invalid"),
            Self::InvalidDescription => {
                formatter.write_str(
                    "SKILL.md description must contain 10 to 200 characters, none of them control or text-hiding",
                )
            }
            Self::InvalidPrivilegeTier => {
                formatter.write_str("SKILL.md privilege_tier must be 0 through 3")
            }
            Self::InvalidRestartPolicy => formatter.write_str("SKILL.md restart_policy is invalid"),
            Self::InvalidChannel(value) => write!(formatter, "invalid SKILL.md channel: {value}"),
            Self::InvalidMessageSchemaVersion(value) => {
                write!(
                    formatter,
                    "invalid SKILL.md message schema version: {value}"
                )
            }
            Self::MissingCapabilitiesSection => {
                formatter.write_str("SKILL.md requires a Capabilities needed section")
            }
            Self::MissingCapabilitiesList => {
                formatter.write_str("SKILL.md capabilities section requires a list")
            }
            Self::AmbiguousCapabilitiesSection => {
                formatter.write_str("SKILL.md capabilities section is ambiguous")
            }
            Self::MissingToolsSection => {
                formatter.write_str("SKILL.md requires a Tools needed section")
            }
            Self::MissingToolsList => formatter.write_str("SKILL.md tools section requires a list"),
            Self::AmbiguousToolsSection => {
                formatter.write_str("SKILL.md tools section is ambiguous")
            }
            Self::InvalidTool(value) => {
                write!(formatter, "invalid SKILL.md tool: {value}")
            }
            Self::MissingToolCapabilitiesSection => {
                formatter.write_str("SKILL.md requires a Tool capabilities needed section")
            }
            Self::MissingToolCapabilitiesList => {
                formatter.write_str("SKILL.md tool capabilities section requires a list")
            }
            Self::AmbiguousToolCapabilitiesSection => {
                formatter.write_str("SKILL.md tool capabilities section is ambiguous")
            }
            Self::InvalidToolCapability(value) => {
                write!(formatter, "invalid SKILL.md tool capability: {value}")
            }
            Self::DuplicateToolCapability(value) => {
                write!(formatter, "duplicate SKILL.md tool capability: {value}")
            }
            Self::DuplicateTool(value) => {
                write!(formatter, "duplicate SKILL.md tool: {value}")
            }
            Self::InvalidCapability(value) => {
                write!(formatter, "invalid SKILL.md capability: {value}")
            }
            Self::UnsupportedCapability(value) => {
                let mut parts = value.splitn(3, ':');
                let category = parts.next().unwrap_or_default();
                let action = parts.next().unwrap_or_default();
                let target = parts.next().unwrap_or_default();
                write!(formatter, "unsupported SKILL.md capability: {value}")?;
                match unsupported_reason(category, action, target) {
                    Some(reason) => write!(formatter, " ({reason})"),
                    None => Ok(()),
                }
            }
            Self::DuplicateCapability(value) => {
                write!(formatter, "duplicate SKILL.md capability: {value}")
            }
            Self::ConflictingCapabilities {
                refused,
                other,
                reason,
            } => write!(
                formatter,
                "conflicting SKILL.md capabilities: {refused} with {other} ({reason})"
            ),
        }
    }
}

impl std::error::Error for SkillParseError {}

/// Parse one caller-provided Level 1 `SKILL.md` document without OS access.
pub fn parse_skill(source: &str) -> Result<ParsedSkill, SkillParseError> {
    let normalized = source.replace("\r\n", "\n");
    let (metadata, body) = split_frontmatter(&normalized)?;
    let document = commonmark_parser::parse(&body);
    let titles = document
        .children
        .iter()
        .filter_map(|node| match node {
            BlockNode::Heading(heading) if heading.level == 1 => {
                Some(inline_text(&heading.children))
            }
            _ => None,
        })
        .filter(|value| !value.trim().is_empty())
        .collect::<Vec<_>>();
    let title = match titles.as_slice() {
        [] => return Err(SkillParseError::MissingTitle),
        [title] => title.clone(),
        _ => return Err(SkillParseError::MultipleTitles),
    };
    // The title and description are what a reviewer reads before signing.
    if title.trim().chars().any(is_deceptive_in_prose) {
        return Err(SkillParseError::InvalidTitle);
    }
    let inferred_description = first_description(&document.children);
    let agent = metadata
        .get("agent")
        .cloned()
        .unwrap_or_else(|| slugify(&title));
    if !valid_identifier(&agent) || agent.len() > 64 {
        return Err(SkillParseError::InvalidAgent);
    }
    let description = metadata
        .get("description")
        .cloned()
        .or(inferred_description)
        .ok_or(SkillParseError::InvalidDescription)?;
    if !(10..=200).contains(&description.chars().count())
        || description.chars().any(is_deceptive_in_prose)
    {
        return Err(SkillParseError::InvalidDescription);
    }
    let privilege_tier = metadata
        .get("privilege_tier")
        .map(|value| {
            value
                .parse::<u8>()
                .map_err(|_| SkillParseError::InvalidPrivilegeTier)
        })
        .transpose()?
        .unwrap_or(0);
    if privilege_tier > 3 {
        return Err(SkillParseError::InvalidPrivilegeTier);
    }
    let restart_policy = metadata
        .get("restart_policy")
        .cloned()
        .unwrap_or_else(|| "on-failure".to_string());
    if !matches!(restart_policy.as_str(), "always" | "on-failure" | "never") {
        return Err(SkillParseError::InvalidRestartPolicy);
    }
    let channels = parse_channels(&metadata)?;
    let message_schema_versions = parse_message_schema_versions(&metadata, &channels)?;
    let capabilities = parse_capabilities(&document.children, &agent)?;
    let allowed_tools = parse_allowed_tools(&document.children)?;
    let tool_capabilities = parse_tool_capabilities(&document.children)?;
    let deno_permissions = deno_permissions(&capabilities);
    let manifest = AgentManifest {
        version: MANIFEST_VERSION,
        agent: agent.clone(),
        description,
        privilege_tier,
        channels,
        message_schema_versions,
        vault_access: None,
        capabilities,
        allowed_tools,
        tool_capabilities,
        restart_policy,
        justification: format!(
            "Level 1 agent {agent} requests only the access declared in its SKILL.md."
        ),
    };
    Ok(ParsedSkill {
        title: title.trim().to_string(),
        instructions: body,
        manifest,
        deno_permissions,
    })
}

fn split_frontmatter(source: &str) -> Result<(BTreeMap<String, String>, String), SkillParseError> {
    let mut metadata = BTreeMap::new();
    if !source.starts_with("---\n") {
        return Ok((metadata, source.to_string()));
    }
    let remainder = &source[4..];
    let end = remainder
        .find("\n---\n")
        .ok_or(SkillParseError::UnterminatedFrontmatter)?;
    for raw in remainder[..end].lines() {
        let (key, value) = raw
            .split_once(':')
            .ok_or_else(|| SkillParseError::InvalidFrontmatter(raw.to_string()))?;
        let key = key.trim();
        let value = value.trim();
        if value.is_empty() {
            return Err(SkillParseError::InvalidFrontmatter(raw.to_string()));
        }
        if !matches!(
            key,
            "agent"
                | "description"
                | "privilege_tier"
                | "reads"
                | "writes"
                | "message_schema_versions"
                | "restart_policy"
        ) {
            return Err(SkillParseError::UnknownFrontmatterKey(key.to_string()));
        }
        if metadata.insert(key.to_string(), unquote(value)).is_some() {
            return Err(SkillParseError::DuplicateFrontmatterKey(key.to_string()));
        }
    }
    Ok((metadata, remainder[end + 5..].to_string()))
}

fn unquote(value: &str) -> String {
    if value.len() >= 2
        && ((value.starts_with('"') && value.ends_with('"'))
            || (value.starts_with('\'') && value.ends_with('\'')))
    {
        value[1..value.len() - 1].to_string()
    } else {
        value.to_string()
    }
}

fn first_description(nodes: &[BlockNode]) -> Option<String> {
    let mut saw_title = false;
    for node in nodes {
        match node {
            BlockNode::Heading(heading) if heading.level == 1 => saw_title = true,
            BlockNode::Heading(_) if saw_title => return None,
            BlockNode::Paragraph(paragraph) if saw_title => {
                let value = inline_text(&paragraph.children);
                if !value.trim().is_empty() {
                    return Some(value.trim().to_string());
                }
            }
            _ => {}
        }
    }
    None
}

fn parse_channels(metadata: &BTreeMap<String, String>) -> Result<ChannelAccess, SkillParseError> {
    let mut reads = parse_list(metadata.get("reads"))?;
    let mut writes = parse_list(metadata.get("writes"))?;
    reads.sort();
    writes.sort();
    if reads.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(SkillParseError::InvalidChannel(
            reads
                .windows(2)
                .find(|pair| pair[0] == pair[1])
                .map_or_else(String::new, |pair| pair[0].clone()),
        ));
    }
    if writes.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(SkillParseError::InvalidChannel(
            writes
                .windows(2)
                .find(|pair| pair[0] == pair[1])
                .map_or_else(String::new, |pair| pair[0].clone()),
        ));
    }
    for channel in reads.iter().chain(&writes) {
        if !valid_identifier(channel) {
            return Err(SkillParseError::InvalidChannel(channel.clone()));
        }
    }
    if let Some(channel) = reads.iter().find(|channel| writes.contains(channel)) {
        return Err(SkillParseError::InvalidChannel(channel.clone()));
    }
    Ok(ChannelAccess { reads, writes })
}

fn parse_message_schema_versions(
    metadata: &BTreeMap<String, String>,
    channels: &ChannelAccess,
) -> Result<BTreeMap<String, u32>, SkillParseError> {
    let declared_channels = channels
        .reads
        .iter()
        .chain(&channels.writes)
        .cloned()
        .collect::<BTreeSet<_>>();
    let Some(raw) = metadata.get("message_schema_versions") else {
        return Ok(declared_channels
            .into_iter()
            .map(|channel| (channel, 1))
            .collect());
    };
    let mut versions = BTreeMap::new();
    for declaration in parse_list(Some(raw))? {
        let (channel, version) = declaration
            .split_once('=')
            .ok_or_else(|| SkillParseError::InvalidMessageSchemaVersion(declaration.clone()))?;
        if !valid_identifier(channel) || !declared_channels.contains(channel) {
            return Err(SkillParseError::InvalidMessageSchemaVersion(declaration));
        }
        let version = version
            .parse::<u32>()
            .map_err(|_| SkillParseError::InvalidMessageSchemaVersion(declaration.clone()))?;
        if version == 0 || versions.insert(channel.to_string(), version).is_some() {
            return Err(SkillParseError::InvalidMessageSchemaVersion(declaration));
        }
    }
    if versions.keys().collect::<BTreeSet<_>>() != declared_channels.iter().collect::<BTreeSet<_>>()
    {
        return Err(SkillParseError::InvalidMessageSchemaVersion(raw.clone()));
    }
    Ok(versions)
}

fn parse_list(value: Option<&String>) -> Result<Vec<String>, SkillParseError> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    if !(value.starts_with('[') && value.ends_with(']')) {
        return Err(SkillParseError::InvalidFrontmatter(value.clone()));
    }
    let inner = &value[1..value.len() - 1];
    if inner.trim().is_empty() {
        return Ok(Vec::new());
    }
    Ok(inner.split(',').map(|part| unquote(part.trim())).collect())
}

/// Parse the required `## Tools needed` section into sorted D18D tool ids.
///
/// Required rather than optional, and `- none` is the way to say "calls no
/// tools" -- the same shape `## Capabilities needed` already uses. Manifest
/// schema v3 requires `allowed_tools` precisely so that "calls no tools" is
/// declared instead of defaulted into; letting an absent section mean an empty
/// list here would put the default back one layer up and undo that.
/// Parse the required `## Tool capabilities needed` section.
///
/// These are D18D tool-capability names matched against a `ToolDefinition`'s
/// `required_capabilities` (`smart_home`, `smart_home.events`) -- a different
/// namespace from both the operating-system capabilities above and the tool
/// identifiers below. Single-segment names are legal here and are not legal as
/// tool ids.
fn parse_tool_capabilities(nodes: &[BlockNode]) -> Result<Vec<String>, SkillParseError> {
    let items = section_items(
        nodes,
        "tool capabilities needed",
        SkillParseError::MissingToolCapabilitiesSection,
        SkillParseError::MissingToolCapabilitiesList,
        SkillParseError::AmbiguousToolCapabilitiesSection,
        SkillParseError::InvalidToolCapability,
    )?;
    let Some(items) = items else {
        return Ok(Vec::new());
    };
    let mut names = Vec::new();
    let mut seen = BTreeSet::new();
    for value in items {
        // Colon-delimited scope (`smart_home:read`), matching
        // `chief-of-staff-host-runtime`'s `validate_capability`. Note the
        // separator differs from a tool identifier's `.` -- these are two
        // namespaces that look alike and are not interchangeable.
        if !(1..=128).contains(&value.len()) || !valid_capability_scope(&value) {
            return Err(SkillParseError::InvalidToolCapability(value));
        }
        if !seen.insert(value.clone()) {
            return Err(SkillParseError::DuplicateToolCapability(value));
        }
        if names.len() >= MAX_TOOL_CAPABILITIES {
            return Err(SkillParseError::InvalidToolCapability(value));
        }
        names.push(value);
    }
    names.sort();
    Ok(names)
}

/// Read one required section's literal bullet texts.
///
/// `None` means the list was exactly `- none`. Shared so a third section does
/// not copy the scan a third time -- the tools section already showed that the
/// copied shape carries a copied bug.
fn section_items(
    nodes: &[BlockNode],
    heading: &str,
    missing_section: SkillParseError,
    missing_list: SkillParseError,
    ambiguous: SkillParseError,
    invalid: fn(String) -> SkillParseError,
) -> Result<Option<Vec<String>>, SkillParseError> {
    if count_headings(nodes, heading) > 1 {
        return Err(ambiguous);
    }
    let sections = nodes
        .iter()
        .enumerate()
        .filter_map(|(index, node)| match node {
            BlockNode::Heading(node) if node.level == 2 => literal_inline_text(&node.children)
                .is_some_and(|text| text.trim().eq_ignore_ascii_case(heading))
                .then_some(index),
            _ => None,
        })
        .collect::<Vec<_>>();
    let section = match sections.as_slice() {
        [] => return Err(missing_section),
        [section] => *section,
        _ => return Err(ambiguous),
    };
    let lists = nodes[section + 1..]
        .iter()
        .take_while(|node| !matches!(node, BlockNode::Heading(_)))
        .filter_map(|node| match node {
            BlockNode::List(list) => Some(list),
            _ => None,
        })
        .collect::<Vec<_>>();
    let list = match lists.as_slice() {
        [] => return Err(missing_list),
        [list] => *list,
        _ => return Err(ambiguous),
    };
    let mut items = Vec::new();
    for child in &list.children {
        let blocks = match child {
            ListChildNode::ListItem(item) => &item.children,
            ListChildNode::TaskItem(item) => &item.children,
        };
        let Some(value) = literal_item_text(blocks).map(|text| text.trim().to_string()) else {
            return Err(invalid(block_text(blocks).trim().to_string()));
        };
        if value.eq_ignore_ascii_case("none") {
            if list.children.len() != 1 {
                return Err(invalid(value));
            }
            return Ok(None);
        }
        items.push(value);
    }
    Ok(Some(items))
}

fn count_headings(nodes: &[BlockNode], heading: &str) -> usize {
    nodes
        .iter()
        .map(|node| match node {
            BlockNode::Heading(value) if value.level == 2 => usize::from(
                literal_inline_text(&value.children)
                    .is_some_and(|text| text.trim().eq_ignore_ascii_case(heading)),
            ),
            BlockNode::Blockquote(value) => count_headings(&value.children, heading),
            BlockNode::List(value) => value
                .children
                .iter()
                .map(|child| match child {
                    ListChildNode::ListItem(item) => count_headings(&item.children, heading),
                    ListChildNode::TaskItem(item) => count_headings(&item.children, heading),
                })
                .sum(),
            _ => 0,
        })
        .sum()
}

fn valid_capability_scope(value: &str) -> bool {
    !value.is_empty()
        && value.split(':').all(|segment| {
            !segment.is_empty()
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
        })
}

fn parse_allowed_tools(nodes: &[BlockNode]) -> Result<Vec<String>, SkillParseError> {
    let Some(items) = section_items(
        nodes,
        "tools needed",
        SkillParseError::MissingToolsSection,
        SkillParseError::MissingToolsList,
        SkillParseError::AmbiguousToolsSection,
        SkillParseError::InvalidTool,
    )?
    else {
        return Ok(Vec::new());
    };
    let mut tools = Vec::new();
    let mut seen = BTreeSet::new();
    for value in items {
        if !valid_tool_id(&value) || !(3..=128).contains(&value.len()) {
            return Err(SkillParseError::InvalidTool(value));
        }
        if !seen.insert(value.clone()) {
            return Err(SkillParseError::DuplicateTool(value));
        }
        if tools.len() >= MAX_ALLOWED_TOOLS {
            return Err(SkillParseError::InvalidTool(value));
        }
        tools.push(value);
    }
    // The manifest stores tools sorted and validates that invariant, so two
    // skills listing the same tools generate byte-identical manifests.
    tools.sort();
    Ok(tools)
}

/// A D18D tool identifier: two or more dot-separated segments, each starting
/// with a lowercase letter. A bare namespace is rejected -- it names no tool,
/// and would invite prefix matching in the broker.
fn valid_tool_id(value: &str) -> bool {
    let mut count = 0usize;
    for segment in value.split('.') {
        count += 1;
        if !segment
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase())
            || !segment
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        {
            return false;
        }
    }
    count >= 2
}

fn parse_capabilities(
    nodes: &[BlockNode],
    agent: &str,
) -> Result<Vec<Capability>, SkillParseError> {
    let Some(items) = section_items(
        nodes,
        "capabilities needed",
        SkillParseError::MissingCapabilitiesSection,
        SkillParseError::MissingCapabilitiesList,
        SkillParseError::AmbiguousCapabilitiesSection,
        SkillParseError::InvalidCapability,
    )?
    else {
        return Ok(Vec::new());
    };
    let mut capabilities = Vec::new();
    let mut seen = BTreeSet::new();
    for value in items {
        let (specification, justification) = value
            .split_once(" | ")
            .map_or((value.as_str(), None), |(left, right)| {
                (left, Some(right.trim()))
            });
        let mut parts = specification.splitn(3, ':');
        let category = parts.next().unwrap_or_default().trim();
        let action = parts.next().unwrap_or_default().trim();
        let target = parts.next().unwrap_or_default().trim();
        if !valid_capability(category, action)
            || target.is_empty()
            || target
                .bytes()
                .any(|byte| byte == b',' || byte.is_ascii_control())
            // The generated manifest must be one `parse_manifest` admits.
            || (category == "net" && !valid_net_target(action, target))
        {
            return Err(SkillParseError::InvalidCapability(value));
        }
        // Refused, not silently dropped: a declaration that grants nothing
        // would mislead its author and whoever signs the manifest.
        if unsupported_reason(category, action, target).is_some() {
            return Err(SkillParseError::UnsupportedCapability(format!(
                "{category}:{action}:{target}"
            )));
        }
        if !valid_skill_target(category, target) {
            return Err(SkillParseError::InvalidCapability(value));
        }
        let key = format!("{category}:{action}:{target}");
        if !seen.insert(key.clone()) {
            return Err(SkillParseError::DuplicateCapability(key));
        }
        let justification = match justification {
            Some(text) if text.chars().any(is_deceptive_in_prose) || visible_length(text) < 10 => {
                return Err(SkillParseError::InvalidCapability(value));
            }
            Some(text) => text.to_string(),
            None => format!("Declared by the {agent} SKILL.md agent."),
        };
        capabilities.push(Capability {
            category: category.to_string(),
            action: action.to_string(),
            target: target.to_string(),
            justification,
        });
    }
    capabilities.sort();
    refuse_conflicts(&capabilities)?;
    Ok(capabilities)
}

/// Refuse grants that are only dangerous together.
///
/// ```text
///   env:read:X  + any proc:exec        Deno lets X be set, and the program
///                                      inherits it, so X steers the program
///   env:read:X_PROXY + any net:connect setting it could route traffic outside
///                                      the granted hosts
///   fs:write:D  + proc:exec:D/...      the skill can replace the program
///   fs:write:é  + proc:exec:/...       non-ASCII case or Unicode folding could
///                                      make the two names one file
/// ```
///
/// Paths are compared without regard to ASCII case, because the default
/// filesystems of macOS and Windows ignore it. Folding beyond ASCII (and
/// normalisation, so `e` plus an accent against the one-character `é`) is not
/// attempted: beside an absolute `proc:exec`, a non-ASCII write path is refused.
///
/// These rules see only absolute paths as written. They cannot resolve a bare
/// program name, a `~/` directory or a symbolic link.
fn refuse_conflicts(capabilities: &[Capability]) -> Result<(), SkillParseError> {
    let holding = |category: &'static str, action: &'static str| {
        capabilities.iter().filter(move |capability| {
            capability.category == category && capability.action == action
        })
    };
    let conflict = |refused: &Capability, other: &Capability, reason| {
        let name = |c: &Capability| format!("{}:{}:{}", c.category, c.action, c.target);
        Err(SkillParseError::ConflictingCapabilities {
            refused: name(refused),
            other: name(other),
            reason,
        })
    };
    // No list of dangerous variable names: any of them may steer some program.
    if let (Some(variable), Some(program)) = (
        holding("env", "read").next(),
        holding("proc", "exec").next(),
    ) {
        return conflict(
            variable,
            program,
            "the environment grant would also steer the programs it runs",
        );
    }
    // Variable names are compared without regard to case: programs commonly
    // read `http_proxy` as well as `HTTP_PROXY`.
    let proxy = holding("env", "read")
        .find(|variable| variable.target.to_ascii_uppercase().ends_with("_PROXY"));
    if let (Some(variable), Some(host)) = (proxy, holding("net", "connect").next()) {
        return conflict(
            variable,
            host,
            "the grant also lets the proxy be set, routing traffic outside the granted hosts",
        );
    }
    if let (Some(program), Some(directory)) = (
        holding("proc", "exec").find(|program| program.target.starts_with('/')),
        holding("fs", "write").find(|write| !write.target.is_ascii()),
    ) {
        return conflict(
            directory,
            program,
            "a non-ASCII path could be another spelling of the program's directory",
        );
    }
    for program in holding("proc", "exec") {
        if let Some(directory) =
            holding("fs", "write").find(|write| path_contains(&write.target, &program.target))
        {
            return conflict(
                program,
                directory,
                "the skill could replace the program it runs",
            );
        }
    }
    Ok(())
}

/// Whether the absolute `path` is `directory` or lies below it, comparing whole
/// components, so that `/srv/tools` does not contain `/srv/toolsmith`. ASCII
/// case is ignored, so that `/srv/Tools` does contain `/srv/tools/run`.
fn path_contains(directory: &str, path: &str) -> bool {
    let (Some(directory), Some(path)) = (directory.strip_prefix('/'), path.strip_prefix('/'))
    else {
        return false;
    };
    let mut below = path.split('/');
    directory
        .strip_suffix('/')
        .unwrap_or(directory)
        .split('/')
        .all(|component| {
            below
                .next()
                .is_some_and(|other| other.eq_ignore_ascii_case(component))
        })
}

fn valid_capability(category: &str, action: &str) -> bool {
    matches!(
        (category, action),
        ("fs", "read" | "write" | "create" | "delete" | "list")
            | ("net", "connect" | "listen" | "dns")
            | ("proc", "exec" | "fork" | "signal")
            | ("env", "read" | "write")
            | ("ffi", "call" | "load")
            | ("time", "read" | "sleep")
            | ("stdin", "read")
            | ("stdout", "write")
    )
}

/// Why a skill cannot be granted `category:action:target`, or `None` if it can.
///
/// Every pair here is in the taxonomy, so a hand-written manifest may still
/// name it. A skill may not, because the only Deno flag for it grants more
/// than the words say:
///
/// ```text
///   declared      the flag it would need   what that flag also allows
///   net:listen    --allow-net              outbound connections
///   proc:signal   --allow-run              executing the program
///   proc:fork     --allow-run              executing the program
///   env:write     --allow-env              reading the variable
///   env:read:LD_* --allow-env              setting what the dynamic loader
///   env:read:DYLD_*                        of a child process will load
///   fs:list       --allow-read             reading file contents
///   fs:create     --allow-write            overwriting and removing
///   fs:delete     --allow-write            creating and overwriting
///   ffi:*         --allow-ffi              anything at all: native code runs
///                                          outside Deno's sandbox
/// ```
fn unsupported_reason(category: &str, action: &str, target: &str) -> Option<&'static str> {
    match (category, action) {
        ("env", "read") if target.starts_with("LD_") || target.starts_with("DYLD_") => {
            Some("the dynamic loader reads it, and the grant also lets it be set")
        }
        ("net", "listen") => Some("skills cannot listen yet"),
        ("proc", "fork" | "signal") => Some("Deno can only grant executing a program"),
        ("env", "write") => Some("Deno cannot grant writing a variable without reading it"),
        ("fs", "list") => Some("Deno cannot grant listing without reading file contents"),
        ("fs", "create" | "delete") => {
            Some("Deno cannot grant this without also granting overwrite")
        }
        ("ffi", _) => Some("native code escapes the sandbox"),
        _ => None,
    }
}

/// Whether `target` names exactly one thing of its category.
///
/// `net` targets are checked by [`valid_net_target`] instead. The remaining
/// categories (`time`, `stdin`, `stdout`) become no flag, so their targets are
/// not restricted here.
fn valid_skill_target(category: &str, target: &str) -> bool {
    match category {
        "proc" => valid_program(target),
        "env" => valid_variable_name(target),
        "fs" => valid_fs_path(target),
        _ => true,
    }
}

/// Characters that could turn one name into a pattern or a list, or that a
/// reader cannot see. Exactly these are refused:
///
/// - `* ? [ ] { }` (patterns), `,` (a list) and `\` (Windows reads it as a
///   separator, which would hide a `..` component from the check below);
/// - control characters (Unicode category Cc);
/// - the default-ignorable (invisible) characters and the separators in
///   [`is_invisible`].
///
/// Other non-ASCII text passes, including look-alike letters, so this is not a
/// defence against every name that reads like another.
fn has_pattern_or_control(target: &str) -> bool {
    target.chars().any(|character| {
        matches!(character, '*' | '?' | '[' | ']' | '{' | '}' | ',' | '\\')
            || character.is_control()
            || is_invisible(character)
    })
}

/// Characters that draw nothing or reorder what is around them, so that the
/// name a reviewer sees is not the name that is granted. `char::is_control`
/// covers none of them.
///
/// The first group is the whole Unicode property
/// `Default_Ignorable_Code_Point`, as listed in `DerivedCoreProperties.txt` of
/// Unicode 15.0 (unchanged in 16.0). It includes code points that are still
/// unassigned but are reserved to be ignorable. The second group is not in that
/// property: line and paragraph separators and interlinear annotation.
fn is_invisible(character: char) -> bool {
    matches!(
        character,
        // Default_Ignorable_Code_Point
        '\u{ad}'                     // soft hyphen
        | '\u{34f}'                  // combining grapheme joiner
        | '\u{61c}'                  // Arabic letter mark
        | '\u{115f}'..='\u{1160}'     // Hangul fillers
        | '\u{17b4}'..='\u{17b5}'     // Khmer inherent vowels
        | '\u{180b}'..='\u{180f}'     // Mongolian variation selectors, separator
        | '\u{200b}'..='\u{200f}'     // zero width, left and right marks
        | '\u{202a}'..='\u{202e}'     // bidi embed and override
        | '\u{2060}'..='\u{206f}'     // word joiner, invisible operators, isolates
        | '\u{3164}'                 // Hangul filler
        | '\u{fe00}'..='\u{fe0f}'     // variation selectors
        | '\u{feff}'                 // zero width no-break space
        | '\u{ffa0}'                 // halfwidth Hangul filler
        | '\u{fff0}'..='\u{fff8}'     // reserved
        | '\u{1bca0}'..='\u{1bca3}'   // shorthand format controls
        | '\u{1d173}'..='\u{1d17a}'   // musical beams, ties, slurs
        | '\u{e0000}'..='\u{e0fff}'   // tags, variation selectors supplement
        // Also refused
        | '\u{2028}'..='\u{2029}'     // line and paragraph separators
        | '\u{fff9}'..='\u{fffb}'     // interlinear annotation
    )
}

/// Characters refused in text a reviewer reads: the title, the description and
/// each capability's justification.
///
/// This set is narrower than [`is_invisible`] on purpose. Prose may join emoji
/// with U+200D and select their style with a variation selector, so those stay
/// legal. What is refused can reorder a sentence (bidi marks, embeddings,
/// overrides and isolates), hide inside a word (U+200B, U+2060, U+FEFF), carry text that
/// is never drawn (tags), or is a control character.
fn is_deceptive_in_prose(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{61c}'
                | '\u{200e}'..='\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
                | '\u{200b}'
                | '\u{2060}'
                | '\u{feff}'
                | '\u{e0000}'..='\u{e007f}'
        )
}

/// How many characters of `text` a reader can see: not whitespace, control or
/// invisible.
fn visible_length(text: &str) -> usize {
    text.chars()
        .filter(|&c| !c.is_whitespace() && !c.is_control() && !is_invisible(c))
        .count()
}

/// Whether every `/`-separated component names something: none is empty, `.`
/// or `..`. `a//b`, `a/.` and `a/..` all spell some other path.
fn plain_components(path: &str) -> bool {
    path.split('/')
        .all(|component| !matches!(component, "" | "." | ".."))
}

/// Whether an absolute path (given without its leading `/`) is at or below a
/// kernel or device interface, or an alias prefix: `/proc`, `/sys`, `/dev`, or
/// macOS's `/.vol` (any file by volume and inode number), `/.nofollow` and
/// `/.resolve` (another spelling of any path). These are not ordinary files:
/// through them a process reaches the whole disk (`/proc/self/root`), other
/// processes and raw devices.
///
/// ASCII case is ignored, because a case-insensitive filesystem opens `/DEV`
/// as `/dev`.
fn is_system_path(path: &str) -> bool {
    let first = path.split('/').next().unwrap_or_default();
    ["proc", "sys", "dev", ".vol", ".nofollow", ".resolve"]
        .iter()
        .any(|name| first.eq_ignore_ascii_case(name))
}

/// An executable for `proc:exec`: a bare program name or an absolute path.
///
/// ```text
///   git, python3.12, /usr/bin/git    ok
///   *, git*                          NO    more than one program
///   ./run.sh, bin/git, ~/bin/git     NO    relative: depends on where it runs
///   git status                       NO    a command line, not a program
///   g\u{456}t (Cyrillic)               NO    not printable ASCII
///   /usr/bin/, /usr/../bin/sh        NO    not one plain file path
///   /proc/self/exe, /DEV/x           NO    an alias, see `is_system_path`
/// ```
fn valid_program(target: &str) -> bool {
    // `is_ascii_graphic` is printable ASCII without the space.
    if has_pattern_or_control(target)
        || !target.bytes().all(|byte| byte.is_ascii_graphic())
        || target.contains("..")
    {
        return false;
    }
    match target.strip_prefix('/') {
        // `/proc/self/root/srv/tools/run` is another name for
        // `/srv/tools/run`, which would slip past the write-over-program check.
        Some(path) => !is_system_path(path) && plain_components(path),
        None => !target.contains('/') && !matches!(target, "" | "." | "~"),
    }
}

/// One environment variable name: `[A-Za-z_][A-Za-z0-9_]*`.
///
/// Deno reads `PREFIX*` as every variable with that prefix, so this is an
/// allowlist of characters and not a search for `*`.
fn valid_variable_name(target: &str) -> bool {
    target
        .bytes()
        .next()
        .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
        && target
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// An `fs` target: an absolute path, or a path below `~/`.
///
/// ```text
///   /tmp/cache, /tmp/cache/, ~/notes      ok
///   /, ~, ~/, $HOME                       NO    the whole disk or home
///   cache, ./cache, ~alice/x              NO    relative to something unstated
///   /a/../b, /a/./b, /a//b                NO    spells some other path
///   /var/*.log                            NO    a pattern
///   /proc, /sys/x, /Dev/sda, /.vol/1      NO    kernel and device interfaces
/// ```
///
/// A grant on a directory covers everything below it. The parser has no
/// filesystem, so it cannot tell that an absolute path such as `/home/alice`
/// is a home directory, or where a symbolic link leads. [`is_system_path`] says
/// which absolute paths are never files.
fn valid_fs_path(target: &str) -> bool {
    let Some(path) = target
        .strip_prefix('/')
        .or_else(|| target.strip_prefix("~/"))
    else {
        return false;
    };
    let system = target.starts_with('/') && is_system_path(path);
    !system
        && !has_pattern_or_control(target)
        && plain_components(path.strip_suffix('/').unwrap_or(path))
}

/// Lower the declared capabilities into Deno permission flags.
///
/// A projection may only narrow what was declared, so each arm names one
/// `category:action` pair and there is no catch-all by category:
///
/// ```text
///   declared                      projected
///   fs:read:/srv/data             --allow-read=/srv/data
///   fs:write:/srv/out             --allow-write=/srv/out
///   fs:read:~/notes               nothing: Deno does not expand `~`, so the
///                                 flag would name a directory under the
///                                 working directory instead
///   net:connect:api.example:443   --allow-net=api.example:443
///   net:dns:api.example           nothing: a port-less entry would allow every
///                                 port, and a connect grant already resolves
///                                 its own host name
///   proc:exec:git                 --allow-run=git
///   env:read:HOME                 --allow-env=HOME (Deno also lets it be set
///                                 and deleted, and child processes inherit
///                                 the value)
///   anything else                 nothing
/// ```
///
/// The duties of a launcher that grants a `~/` path are listed on
/// [`ParsedSkill::deno_permissions`].
fn deno_permissions(capabilities: &[Capability]) -> Vec<String> {
    let mut groups: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for capability in capabilities {
        // Never widen an arm to a whole category: see `unsupported_reason` for
        // what each missing action would be given.
        let flag = match (capability.category.as_str(), capability.action.as_str()) {
            ("fs", "read") => Some("--allow-read"),
            ("fs", "write") => Some("--allow-write"),
            ("net", "connect") => Some("--allow-net"),
            ("proc", "exec") => Some("--allow-run"),
            ("env", "read") => Some("--allow-env"),
            _ => None,
        };
        let unexpanded_home = capability.category == "fs" && capability.target.starts_with('~');
        if let Some(flag) = flag.filter(|_| !unexpanded_home) {
            groups.entry(flag).or_default().insert(&capability.target);
        }
    }
    groups
        .into_iter()
        .map(|(flag, targets)| {
            format!(
                "{flag}={}",
                targets.into_iter().collect::<Vec<_>>().join(",")
            )
        })
        .collect()
}

fn valid_identifier(value: &str) -> bool {
    value.len() >= 2
        && value
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && !value.ends_with('-')
}

fn slugify(value: &str) -> String {
    let mut output = String::new();
    for character in value.chars() {
        if character.is_ascii_alphanumeric() {
            output.push(character.to_ascii_lowercase());
        } else if !output.is_empty() && !output.ends_with('-') {
            output.push('-');
        }
    }
    output.trim_end_matches('-').to_string()
}

fn block_text(nodes: &[BlockNode]) -> String {
    nodes
        .iter()
        .map(|node| match node {
            BlockNode::Paragraph(value) => inline_text(&value.children),
            BlockNode::Heading(value) => inline_text(&value.children),
            BlockNode::List(value) => value
                .children
                .iter()
                .map(|child| match child {
                    ListChildNode::ListItem(item) => block_text(&item.children),
                    ListChildNode::TaskItem(item) => block_text(&item.children),
                })
                .collect::<Vec<_>>()
                .join(" "),
            BlockNode::Blockquote(value) => block_text(&value.children),
            _ => String::new(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Extract inline text ONLY when every node is literal, else `None`.
///
/// `inline_text` is for prose. It is unsafe for anything that becomes an
/// authorization decision, because it resolves an image to its **alt text**,
/// drops raw inline HTML while keeping the text around it, and concatenates
/// with no separator. Each of those lets a tool identifier be authorized that
/// a reader cannot see:
///
/// ```text
///   - ![&#97;dmin&#46;exec&#95;all](pixel.png)     -> "admin.exec_all"
///   - context.read<span hidden>_write_all</span>  -> "context.read_write_all"
///   - artifact<span></span>.<span></span>write    -> "artifact.write"
/// ```
///
/// The first renders as a picture and the second renders as `context.read`, so
/// the rendered document and a source diff are defeated at the same time.
///
/// Only `Text` and `CodeSpan` survive here. A code span is allowed because it
/// renders as its own literal content; everything else -- images, raw HTML,
/// links, autolinks, emphasis, breaks -- is rejected rather than flattened.
///
/// One residual is accepted knowingly: HTML entity references decode into
/// `Text` before this sees them, so `admin&period;exec_all` still yields
/// `admin.exec_all`. That case renders faithfully, so a reader of the rendered
/// document sees the real identifier; only a raw-bytes grep is fooled. The
/// answer to that is to scan the signed manifest's `allowed_tools` rather than
/// the Markdown, which is what declaring it in the manifest is for.
fn literal_inline_text(nodes: &[InlineNode]) -> Option<String> {
    let mut text = String::new();
    for node in nodes {
        match node {
            InlineNode::Text(value) => text.push_str(&value.value),
            InlineNode::CodeSpan(value) => text.push_str(&value.value),
            _ => return None,
        }
    }
    Some(text)
}

/// A list item's literal text, if it is exactly one paragraph of literal inlines.
fn literal_item_text(blocks: &[BlockNode]) -> Option<String> {
    match blocks {
        [BlockNode::Paragraph(paragraph)] => literal_inline_text(&paragraph.children),
        _ => None,
    }
}

fn inline_text(nodes: &[InlineNode]) -> String {
    nodes
        .iter()
        .map(|node| match node {
            InlineNode::Text(value) => value.value.clone(),
            InlineNode::Emphasis(value) => inline_text(&value.children),
            InlineNode::Strong(value) => inline_text(&value.children),
            InlineNode::Strikethrough(value) => inline_text(&value.children),
            InlineNode::CodeSpan(value) => value.value.clone(),
            InlineNode::Link(value) => inline_text(&value.children),
            InlineNode::Image(value) => value.alt.clone(),
            InlineNode::Autolink(value) => value.destination.clone(),
            InlineNode::HardBreak(_) | InlineNode::SoftBreak(_) => " ".to_string(),
            InlineNode::RawInline(_) => String::new(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use document_ast::{
        AutolinkNode, BlockquoteNode, CodeSpanNode, EmphasisNode, HardBreakNode, HeadingNode,
        ImageNode, LinkNode, ListItemNode, ListNode, ParagraphNode, RawInlineNode, SoftBreakNode,
        StrikethroughNode, StrongNode, TaskItemNode, TextNode,
    };

    const MINIMAL: &str = "# Weather Reporter\n\nYou are a weather reporting agent for friendly local forecasts.\n\n## Capabilities needed\n- net:connect:api.weather.gov:443\n\n## Output format\nBe brief.\n\n## Tools needed\n- none\n\n## Tool capabilities needed\n- none\n";

    #[test]
    fn issue_example_infers_safe_defaults_and_permissions() {
        let skill = parse_skill(MINIMAL).unwrap();
        assert_eq!(skill.title, "Weather Reporter");
        assert_eq!(skill.manifest.agent, "weather-reporter");
        assert_eq!(skill.manifest.version, MANIFEST_VERSION);
        assert_eq!(skill.manifest.privilege_tier, 0);
        assert_eq!(skill.manifest.channels, ChannelAccess::default());
        assert!(skill.manifest.message_schema_versions.is_empty());
        assert_eq!(skill.manifest.restart_policy, "on-failure");
        assert_eq!(skill.deno_permissions, ["--allow-net=api.weather.gov:443"]);
        assert!(skill.instructions.starts_with("# Weather Reporter"));
    }

    #[test]
    fn frontmatter_overrides_metadata_and_sorts_runtime_access() {
        let source = "---\nagent: 'forecast-agent'\ndescription: \"Produces precise forecasts for subscribed cities.\"\nprivilege_tier: 1\nreads: [weather-requests]\nwrites: [weather-reports]\nmessage_schema_versions: [weather-requests=1, weather-reports=2]\nrestart_policy: always\n---\n# Forecast\n\nIgnored description because frontmatter wins.\n\n## Capabilities needed\n- fs:write:/tmp/cache | Stores short-lived forecast cache data.\n- net:connect:api.weather.gov:443\n- fs:read:/tmp/cache\n- net:dns:api.weather.gov\n\n## Tools needed\n- none\n\n## Tool capabilities needed\n- none\n";
        let skill = parse_skill(source).unwrap();
        assert_eq!(skill.manifest.agent, "forecast-agent");
        assert_eq!(skill.manifest.channels.reads, ["weather-requests"]);
        assert_eq!(skill.manifest.channels.writes, ["weather-reports"]);
        assert_eq!(
            skill.manifest.message_schema_version("weather-requests"),
            Some(1)
        );
        assert_eq!(
            skill.manifest.message_schema_version("weather-reports"),
            Some(2)
        );
        assert_eq!(
            skill.deno_permissions,
            [
                "--allow-net=api.weather.gov:443",
                "--allow-read=/tmp/cache",
                "--allow-write=/tmp/cache",
            ]
        );
        assert!(!skill.instructions.contains("privilege_tier"));
        let json = skill.manifest.to_json().unwrap();
        assert!(json.contains("\"target\": \"/tmp/cache\""));
        assert!(json.contains("\"reads\": {\n      \"weather-requests\": 1\n    }"));
        assert!(json.contains("\"weather-reports\": 2"));
    }

    #[test]
    fn explicit_none_produces_empty_profile_and_schema_json() {
        let source = "# Greeter\n\nGreets the user without external operating-system access.\n\n## Capabilities needed\n- none\n\n## Tools needed\n- none\n\n## Tool capabilities needed\n- none\n";
        let skill = parse_skill(source).unwrap();
        assert!(skill.manifest.capabilities.is_empty());
        assert!(skill.deno_permissions.is_empty());
        let json = skill.manifest.to_json().unwrap();
        assert!(json.contains("\"agent\": \"greeter\""));
        assert!(json.contains("\"capabilities\": []"));
        assert!(json.ends_with('\n'));
    }

    /// A skill that declares exactly `bullets` as its capabilities.
    fn skill_with_capabilities(bullets: &str) -> String {
        format!(
            "# Net Agent\n\nExercises the projection of network capabilities.\n\n## Capabilities needed\n{bullets}\n## Tools needed\n- none\n\n## Tool capabilities needed\n- none\n"
        )
    }

    #[test]
    fn a_dns_target_never_widens_an_exact_connect_grant() {
        // A port-less `--allow-net` entry allows every port of that host.
        let source = skill_with_capabilities(
            "- net:dns:example.com\n- net:connect:example.com:443\n- net:dns:other.example\n",
        );
        let skill = parse_skill(&source).unwrap();
        assert_eq!(skill.deno_permissions, ["--allow-net=example.com:443"]);
        // The declarations themselves stay in the signed manifest.
        assert_eq!(skill.manifest.capabilities.len(), 3);
    }

    #[test]
    fn a_dns_only_skill_gets_no_net_flag() {
        let source = skill_with_capabilities("- net:dns:example.com\n");
        let skill = parse_skill(&source).unwrap();
        assert!(skill.deno_permissions.is_empty());
    }

    #[test]
    fn refuses_net_listen_by_name() {
        // `--allow-net` covers outbound connections too, so there is no flag a
        // listen declaration could safely become. That holds for any target.
        for target in ["example.com", "127.0.0.1:8080", "0.0.0.0", "*:8080"] {
            let source = skill_with_capabilities(&format!("- net:listen:{target}\n"));
            let error = parse_skill(&source).unwrap_err();
            assert_eq!(
                error.to_string(),
                format!(
                    "unsupported SKILL.md capability: net:listen:{target} (skills cannot listen yet)"
                )
            );
        }
    }

    #[test]
    fn only_connect_is_projected_to_allow_net() {
        // The projection is checked directly as well, so that it stays narrow
        // even if the parser's refusal of `listen` is ever relaxed.
        let capabilities = ["listen", "dns"]
            .map(|action| Capability {
                category: "net".to_string(),
                action: action.to_string(),
                target: "example.com".to_string(),
                justification: "Not an outbound connection grant.".to_string(),
            })
            .to_vec();
        assert!(deno_permissions(&capabilities).is_empty());
    }

    #[test]
    fn taxonomy_permissions_cover_every_mapped_category() {
        let source = skill_with_capabilities(
            "- fs:read:/srv/data\n- fs:write:/srv/out\n- net:connect:example.com:443\n- proc:exec:git\n- stdin:read:stdin\n- stdout:write:stdout\n- time:sleep:clock\n",
        );
        assert_eq!(
            parse_skill(&source).unwrap().deno_permissions,
            [
                "--allow-net=example.com:443",
                "--allow-read=/srv/data",
                "--allow-run=git",
                "--allow-write=/srv/out",
            ]
        );
    }

    /// The flags projected from a skill that declares exactly one capability.
    fn flags_for(capability: &str) -> Vec<String> {
        parse_skill(&skill_with_capabilities(&format!("- {capability}\n")))
            .unwrap_or_else(|error| panic!("{capability}: {error}"))
            .deno_permissions
    }

    fn assert_unsupported(capability: &str) {
        let source = skill_with_capabilities(&format!("- {capability}\n"));
        assert_eq!(
            parse_skill(&source),
            Err(SkillParseError::UnsupportedCapability(
                capability.to_string()
            )),
            "{capability}"
        );
    }

    fn assert_invalid_target(category_action: &str, target: &str) {
        let bullet = format!("{category_action}:{target}");
        let source = skill_with_capabilities(&format!("- `{bullet}`\n"));
        assert!(
            matches!(
                parse_skill(&source),
                Err(SkillParseError::InvalidCapability(_))
            ),
            "{bullet:?} was not refused: {:?}",
            parse_skill(&source).map(|skill| skill.deno_permissions)
        );
    }

    #[test]
    fn every_pair_in_the_taxonomy_projects_to_at_most_its_own_flag() {
        // The projection is checked directly, so that it stays narrow even if
        // one of the parser's refusals is ever relaxed.
        for (category, action, flag) in [
            ("fs", "read", Some("--allow-read")),
            ("fs", "write", Some("--allow-write")),
            ("fs", "list", None),
            ("fs", "create", None),
            ("fs", "delete", None),
            ("net", "connect", Some("--allow-net")),
            ("net", "dns", None),
            ("net", "listen", None),
            ("proc", "exec", Some("--allow-run")),
            ("proc", "fork", None),
            ("proc", "signal", None),
            ("env", "read", Some("--allow-env")),
            ("env", "write", None),
            ("ffi", "call", None),
            ("ffi", "load", None),
            ("time", "read", None),
            ("time", "sleep", None),
            ("stdin", "read", None),
            ("stdout", "write", None),
        ] {
            let capability = Capability {
                category: category.to_string(),
                action: action.to_string(),
                target: "/x".to_string(),
                justification: "Projection table row.".to_string(),
            };
            let expected: Vec<String> = flag.iter().map(|flag| format!("{flag}=/x")).collect();
            assert_eq!(
                deno_permissions(&[capability]),
                expected,
                "{category}:{action}"
            );
        }
    }

    #[test]
    fn only_exec_may_run_a_program() {
        assert_eq!(flags_for("proc:exec:git"), ["--allow-run=git"]);
        assert_eq!(
            flags_for("proc:exec:/usr/bin/python3.12"),
            ["--allow-run=/usr/bin/python3.12"]
        );
        for capability in ["proc:signal:git", "proc:fork:git", "proc:signal:*"] {
            assert_unsupported(capability);
        }
    }

    #[test]
    fn an_exec_target_is_one_program() {
        for target in [
            "*",
            "git*",
            "gi?",
            "[gs]h",
            "{sh,git}",
            "..",
            ".",
            "~",
            "a..b",
            "git,sh",
            "git status",
            "git\u{a0}x",
            "gi\u{85}t",
            "git\tx",
            "./run.sh",
            "bin/git",
            "~/bin/git",
            "/",
            "/usr/bin/",
            "/usr//bin/git",
            "/usr/./bin/git",
            "/usr/../bin/sh",
            "C:\\tools\\git.exe",
        ] {
            assert_invalid_target("proc:exec", target);
        }
    }

    #[test]
    fn a_variable_grant_names_one_variable_for_reading() {
        for name in ["HOME", "_x", "API_KEY_2"] {
            assert_eq!(
                flags_for(&format!("env:read:{name}")),
                [format!("--allow-env={name}")]
            );
        }
        assert_unsupported("env:write:HOME");
        for target in [
            "*",
            "AWS_*",
            "*_KEY",
            "A?",
            "1ABC",
            "A-B",
            "A.B",
            "A=B",
            "A B",
            "HOME,PATH",
            "$HOME",
            "\u{c9}",
        ] {
            assert_invalid_target("env:read", target);
        }
    }

    #[test]
    fn an_empty_target_is_refused_in_every_category() {
        for category_action in ["env:read", "env:write", "proc:exec", "fs:read", "ffi:load"] {
            assert_invalid_target(category_action, "");
        }
    }

    #[test]
    fn fs_read_and_write_each_get_their_own_flag() {
        for path in ["/tmp/cache", "/tmp/cache/", "/srv/my data", "/srv/.hidden"] {
            assert_eq!(
                flags_for(&format!("fs:read:{path}")),
                [format!("--allow-read={path}")]
            );
            assert_eq!(
                flags_for(&format!("fs:write:{path}")),
                [format!("--allow-write={path}")]
            );
        }
        for capability in ["fs:list:/srv", "fs:create:/srv/a", "fs:delete:/srv/a"] {
            assert_unsupported(capability);
        }
    }

    #[test]
    fn a_home_relative_path_is_declared_but_never_passed_to_deno_as_is() {
        let source = skill_with_capabilities(
            "- fs:read:~/notes\n- fs:write:~/notes/out\n- fs:read:/srv/data\n",
        );
        let skill = parse_skill(&source).unwrap();
        assert_eq!(skill.deno_permissions, ["--allow-read=/srv/data"]);
        assert_eq!(skill.manifest.capabilities.len(), 3);
    }

    #[test]
    fn an_fs_target_is_one_path_below_the_root_or_home() {
        for target in [
            "/",
            "//",
            "/.",
            "/..",
            "~",
            "~/",
            "~//",
            "~/.",
            "~/..",
            "~/a/../..",
            "~alice/notes",
            "$HOME",
            "$HOME/notes",
            "notes",
            "./notes",
            "../notes",
            "/a/../b",
            "/a/..",
            "/a/./b",
            "/a//b",
            "/a//",
            "/var/*.log",
            "/var/log?",
            "/var/[ab]",
            "/var/{a,b}",
            "/tmp/one,/tmp/two",
            "/a\\..\\b",
            "C:\\Users",
            "/a\tb",
            "/a\u{85}b",
        ] {
            assert_invalid_target("fs:read", target);
            assert_invalid_target("fs:write", target);
        }
    }

    #[test]
    fn a_skill_cannot_load_native_code() {
        for capability in ["ffi:call:libdemo", "ffi:load:libdemo", "ffi:load:*"] {
            assert_unsupported(capability);
        }
    }

    #[test]
    fn a_refusal_says_why() {
        for (capability, reason) in [
            ("proc:fork:git", "Deno can only grant executing a program"),
            (
                "env:write:HOME",
                "Deno cannot grant writing a variable without reading it",
            ),
            (
                "fs:list:/srv",
                "Deno cannot grant listing without reading file contents",
            ),
            (
                "fs:delete:/srv",
                "Deno cannot grant this without also granting overwrite",
            ),
            ("ffi:load:libdemo", "native code escapes the sandbox"),
        ] {
            assert_eq!(
                SkillParseError::UnsupportedCapability(capability.to_string()).to_string(),
                format!("unsupported SKILL.md capability: {capability} ({reason})")
            );
        }
    }

    /// The message of the refusal for a skill that declares `bullets`.
    fn refusal(bullets: &str) -> String {
        match parse_skill(&skill_with_capabilities(bullets)) {
            Ok(skill) => panic!("{bullets:?} was accepted: {:?}", skill.deno_permissions),
            Err(error) => error.to_string(),
        }
    }

    #[test]
    fn a_dynamic_loader_variable_is_never_granted() {
        for name in ["LD_PRELOAD", "LD_LIBRARY_PATH", "DYLD_INSERT_LIBRARIES"] {
            assert_eq!(
                refusal(&format!("- `env:read:{name}`\n")),
                format!(
                    "unsupported SKILL.md capability: env:read:{name} (the dynamic loader reads it, and the grant also lets it be set)"
                )
            );
        }
        // Only the prefix is special.
        assert_eq!(flags_for("env:read:OLD_PATH"), ["--allow-env=OLD_PATH"]);
    }

    #[test]
    fn a_skill_that_runs_programs_gets_no_environment_grant() {
        // In either order: the rule is about the skill, not the line.
        for bullets in [
            "- env:read:HOME\n- proc:exec:git\n",
            "- proc:exec:/usr/bin/git\n- env:read:HOME\n",
        ] {
            let message = refusal(bullets);
            assert!(
                message.starts_with(
                    "conflicting SKILL.md capabilities: env:read:HOME with proc:exec:"
                ),
                "{message}"
            );
            assert!(
                message.ends_with("(the environment grant would also steer the programs it runs)")
            );
        }
        assert_eq!(flags_for("env:read:HOME"), ["--allow-env=HOME"]);
        assert_eq!(flags_for("proc:exec:git"), ["--allow-run=git"]);
    }

    #[test]
    fn a_kernel_or_device_path_is_refused() {
        for path in [
            "/proc",
            "/proc/",
            "/proc/self/root",
            "/sys",
            "/sys/x",
            "/dev",
            "/dev/sda",
        ] {
            assert_invalid_target("fs:read", path);
            assert_invalid_target("fs:write", path);
        }
        // Whole components are compared, and only from the root.
        for path in ["/procfoo", "/system", "/devices/a", "/srv/dev", "~/dev"] {
            parse_skill(&skill_with_capabilities(&format!("- fs:read:{path}\n")))
                .unwrap_or_else(|error| panic!("{path}: {error}"));
        }
    }

    #[test]
    fn an_invisible_character_is_refused() {
        for character in [
            '\u{ad}',
            '\u{61c}',
            '\u{180e}',
            '\u{200b}',
            '\u{200d}',
            '\u{200e}',
            '\u{2028}',
            '\u{202a}',
            '\u{202e}',
            '\u{2060}',
            '\u{2066}',
            '\u{2069}',
            '\u{feff}',
            '\u{e0041}',
        ] {
            let path = format!("/srv/a{character}b");
            assert_invalid_target("fs:read", &path);
            assert_invalid_target("fs:write", &path);
            assert_invalid_target("proc:exec", &format!("gi{character}t"));
        }
        // Visible non-ASCII stays a legal file name.
        assert_eq!(
            flags_for("fs:read:/srv/caf\u{e9}"),
            ["--allow-read=/srv/caf\u{e9}"]
        );
    }

    #[test]
    fn an_exec_target_is_printable_ascii() {
        for target in ["g\u{456}t", "/usr/bin/caf\u{e9}", "\u{ff47}it"] {
            assert_invalid_target("proc:exec", target);
        }
    }

    #[test]
    fn a_skill_cannot_write_over_a_program_it_runs() {
        for (directory, program) in [
            ("/srv/tools", "/srv/tools/run"),
            ("/srv/tools/", "/srv/tools/bin/run"),
            ("/srv/tools/run", "/srv/tools/run"),
        ] {
            let message = refusal(&format!("- fs:write:{directory}\n- proc:exec:{program}\n"));
            assert_eq!(
                message,
                format!(
                    "conflicting SKILL.md capabilities: proc:exec:{program} with fs:write:{directory} (the skill could replace the program it runs)"
                )
            );
        }
        // A sibling that shares a prefix, a read grant and a bare name are not
        // caught by this rule.
        for bullets in [
            "- fs:write:/srv/tools\n- proc:exec:/srv/toolsmith\n",
            "- fs:write:/srv/tools/out\n- proc:exec:/srv/tools/run\n",
            "- fs:read:/srv/tools\n- proc:exec:/srv/tools/run\n",
            "- fs:write:/srv/tools\n- proc:exec:git\n",
        ] {
            parse_skill(&skill_with_capabilities(bullets))
                .unwrap_or_else(|error| panic!("{bullets:?}: {error}"));
        }
    }

    #[test]
    fn a_kernel_or_device_path_is_refused_in_any_case_and_through_vol() {
        for path in ["/DEV", "/Dev/x", "/PROC/1", "/Sys", "/.vol/1/2", "/.VOL"] {
            assert_invalid_target("fs:read", path);
            assert_invalid_target("fs:write", path);
            assert_invalid_target("proc:exec", path);
        }
        for path in ["/.volume", "/srv/.vol"] {
            parse_skill(&skill_with_capabilities(&format!("- fs:read:{path}\n")))
                .unwrap_or_else(|error| panic!("{path}: {error}"));
        }
    }

    #[test]
    fn a_proc_alias_is_not_an_exec_target() {
        for target in [
            "/proc/self/exe",
            "/proc/self/root/srv/tools/run",
            "/sys/x",
            "/dev/fd/3",
        ] {
            assert_invalid_target("proc:exec", target);
        }
        assert_eq!(
            flags_for("proc:exec:/srv/dev/run"),
            ["--allow-run=/srv/dev/run"]
        );
    }

    #[test]
    fn a_macos_alias_prefix_is_refused() {
        for path in ["/.nofollow/srv/tools/run", "/.RESOLVE/1/2"] {
            assert_invalid_target("fs:read", path);
            assert_invalid_target("fs:write", path);
            assert_invalid_target("proc:exec", path);
        }
    }

    #[test]
    fn a_bidi_mark_is_refused_in_prose() {
        for mark in ['\u{200e}', '\u{200f}', '\u{61c}'] {
            let bullet = format!("- `fs:read:/srv | Reads the{mark}shared notes.`\n");
            assert!(
                matches!(
                    parse_skill(&skill_with_capabilities(&bullet)),
                    Err(SkillParseError::InvalidCapability(_))
                ),
                "{mark:?}"
            );
        }
    }

    #[test]
    fn the_write_over_program_check_ignores_ascii_case() {
        let message = refusal("- fs:write:/srv/Tools\n- proc:exec:/srv/tools/run\n");
        assert_eq!(
            message,
            "conflicting SKILL.md capabilities: proc:exec:/srv/tools/run with fs:write:/srv/Tools (the skill could replace the program it runs)"
        );
    }

    #[test]
    fn a_non_ascii_write_path_is_refused_beside_an_absolute_program() {
        // U+212A KELVIN SIGN folds to `k`; a decomposed accent normalises.
        for directory in ["/srv/\u{212a}it", "/srv/cafe\u{301}", "~/caf\u{e9}"] {
            let message = refusal(&format!(
                "- fs:write:{directory}\n- proc:exec:/srv/kit/run\n"
            ));
            assert_eq!(
                message,
                format!(
                    "conflicting SKILL.md capabilities: fs:write:{directory} with proc:exec:/srv/kit/run (a non-ASCII path could be another spelling of the program's directory)"
                )
            );
        }
        for bullets in [
            "- fs:write:/srv/caf\u{e9}\n- proc:exec:git\n",
            "- fs:read:/srv/caf\u{e9}\n- proc:exec:/usr/bin/git\n",
            "- fs:write:/srv/caf\u{e9}\n",
        ] {
            parse_skill(&skill_with_capabilities(bullets))
                .unwrap_or_else(|error| panic!("{bullets:?}: {error}"));
        }
    }

    #[test]
    fn every_default_ignorable_character_is_invisible() {
        for character in [
            '\u{34f}',
            '\u{115f}',
            '\u{1160}',
            '\u{17b4}',
            '\u{180b}',
            '\u{180f}',
            '\u{2065}',
            '\u{3164}',
            '\u{fe00}',
            '\u{fe0f}',
            '\u{ffa0}',
            '\u{fff0}',
            '\u{1bca0}',
            '\u{1d173}',
            '\u{e0100}',
            '\u{e0fff}',
        ] {
            assert_invalid_target("fs:read", &format!("/srv/a{character}b"));
            assert_invalid_target("fs:write", &format!("/srv/a{character}b"));
        }
    }

    #[test]
    fn a_justification_cannot_hide_or_reorder_text() {
        let with = |justification: &str| {
            parse_skill(&skill_with_capabilities(&format!(
                "- `fs:read:/srv | {justification}`\n"
            )))
        };
        for character in [
            '\u{1b}',
            '\t',
            '\u{85}',
            '\u{202a}',
            '\u{202e}',
            '\u{2066}',
            '\u{2069}',
            '\u{200b}',
            '\u{2060}',
            '\u{feff}',
            '\u{e0041}',
        ] {
            assert!(
                matches!(
                    with(&format!("Reads the{character}shared notes.")),
                    Err(SkillParseError::InvalidCapability(_))
                ),
                "{character:?}"
            );
        }
        // Only what can be seen counts towards the minimum of ten.
        for short in [
            "a b c d e f g h i",
            "abcde\u{200d}\u{200d}\u{fe0f}\u{3164}\u{34f}fghi",
        ] {
            assert!(
                matches!(with(short), Err(SkillParseError::InvalidCapability(_))),
                "{short:?}"
            );
        }
        with("abcdefghij").unwrap();
        // Emoji joiners and variation selectors stay legal in prose.
        with("Reads notes for \u{1f469}\u{200d}\u{1f4bb} \u{2764}\u{fe0f} work.").unwrap();
    }

    #[test]
    fn a_title_or_description_cannot_hide_or_reorder_text() {
        let skill = |title: &str, description: &str| {
            parse_skill(&format!(
                "# {title}\n\n{description}\n\n## Capabilities needed\n- none\n\n## Tools needed\n- none\n\n## Tool capabilities needed\n- none\n"
            ))
        };
        let good = "Reads the shared notes.";
        for character in ['\u{1b}', '\u{202e}', '\u{200b}', '\u{e0041}'] {
            assert!(
                skill(&format!("Note{character}Reader"), good).is_err(),
                "title {character:?}"
            );
            assert_eq!(
                skill("Note Reader", &format!("Reads the{character}shared notes.")),
                Err(SkillParseError::InvalidDescription),
                "description {character:?}"
            );
            let frontmatter = format!(
                "---\ndescription: Reads the{character}shared notes.\n---\n# Note Reader\n\n## Capabilities needed\n- none\n\n## Tools needed\n- none\n\n## Tool capabilities needed\n- none\n"
            );
            assert_eq!(
                parse_skill(&frontmatter),
                Err(SkillParseError::InvalidDescription),
                "frontmatter {character:?}"
            );
        }
        // Wrapped lines and emoji sequences are ordinary prose.
        skill(
            "Note Reader \u{1f469}\u{200d}\u{1f4bb}",
            "Reads the shared\nnotes `across\ntwo` lines\nfor \u{2764}\u{fe0f}.",
        )
        .unwrap();
    }

    #[test]
    fn a_proxy_variable_is_refused_beside_a_connect_grant() {
        for name in ["HTTP_PROXY", "https_proxy", "ALL_PROXY", "NO_PROXY"] {
            let message = refusal(&format!(
                "- env:read:{name}\n- net:connect:example.com:443\n"
            ));
            assert_eq!(
                message,
                format!(
                    "conflicting SKILL.md capabilities: env:read:{name} with net:connect:example.com:443 (the grant also lets the proxy be set, routing traffic outside the granted hosts)"
                )
            );
            assert_eq!(
                flags_for(&format!("env:read:{name}")),
                [format!("--allow-env={name}")]
            );
        }
        parse_skill(&skill_with_capabilities(
            "- env:read:PROXY_USER\n- net:connect:example.com:443\n",
        ))
        .unwrap();
    }

    #[test]
    fn a_skill_with_only_home_paths_gets_no_flags() {
        let source = skill_with_capabilities("- fs:read:~/notes\n- fs:write:~/notes/out\n");
        let skill = parse_skill(&source).unwrap();
        assert!(skill.deno_permissions.is_empty());
        assert_eq!(skill.manifest.capabilities.len(), 2);
    }

    #[test]
    fn a_capability_is_case_sensitive() {
        for capability in ["FS:read:/x", "fs:READ:/x"] {
            assert!(matches!(
                parse_skill(&skill_with_capabilities(&format!("- {capability}\n"))),
                Err(SkillParseError::InvalidCapability(_))
            ));
        }
    }

    #[test]
    fn rejects_frontmatter_failures() {
        assert!(matches!(
            parse_skill("---\nagent: a\n"),
            Err(SkillParseError::UnterminatedFrontmatter)
        ));
        assert!(matches!(
            parse_skill("---\nunknown: x\n---\n# A\n"),
            Err(SkillParseError::UnknownFrontmatterKey(_))
        ));
        assert!(matches!(
            parse_skill("---\nagent: one\nagent: two\n---\n# A\n"),
            Err(SkillParseError::DuplicateFrontmatterKey(_))
        ));
        assert!(matches!(
            parse_skill("---\nagent one\n---\n# A\n"),
            Err(SkillParseError::InvalidFrontmatter(_))
        ));
        assert!(matches!(
            parse_skill("---\nagent:\n---\n# A\n"),
            Err(SkillParseError::InvalidFrontmatter(_))
        ));
    }

    #[test]
    fn rejects_missing_structure_and_bad_metadata() {
        assert_eq!(parse_skill("paragraph"), Err(SkillParseError::MissingTitle));
        assert_eq!(
            parse_skill("# X\n\nLong enough description.\n"),
            Err(SkillParseError::InvalidAgent)
        );
        assert_eq!(
            parse_skill("# Valid Name\n\nshort\n\n## Capabilities needed\n- none\n\n## Tools needed\n- none\n\n## Tool capabilities needed\n- none\n"),
            Err(SkillParseError::InvalidDescription)
        );
        let bad_tier = "---\nprivilege_tier: 4\n---\n# Valid Name\n\nLong enough description.\n\n## Capabilities needed\n- none\n\n## Tools needed\n- none\n\n## Tool capabilities needed\n- none\n";
        assert_eq!(
            parse_skill(bad_tier),
            Err(SkillParseError::InvalidPrivilegeTier)
        );
    }

    #[test]
    fn rejects_invalid_channels_and_restart_policy() {
        let both = "---\nreads: [same-channel]\nwrites: [same-channel]\n---\n# Valid Agent\n\nLong enough description.\n\n## Capabilities needed\n- none\n\n## Tools needed\n- none\n\n## Tool capabilities needed\n- none\n";
        assert_eq!(
            parse_skill(both),
            Err(SkillParseError::InvalidChannel("same-channel".to_string()))
        );
        let restart = both.replace(
            "reads: [same-channel]\nwrites: [same-channel]",
            "restart_policy: sometimes",
        );
        assert_eq!(
            parse_skill(&restart),
            Err(SkillParseError::InvalidRestartPolicy)
        );
        let duplicate = both.replace(
            "reads: [same-channel]\nwrites: [same-channel]",
            "reads: [one-channel, one-channel]",
        );
        assert_eq!(
            parse_skill(&duplicate),
            Err(SkillParseError::InvalidChannel("one-channel".to_string()))
        );
        let duplicate_write = both.replace(
            "reads: [same-channel]\nwrites: [same-channel]",
            "writes: [one-channel, one-channel]",
        );
        assert_eq!(
            parse_skill(&duplicate_write),
            Err(SkillParseError::InvalidChannel("one-channel".to_string()))
        );
        let malformed = both.replace(
            "reads: [same-channel]\nwrites: [same-channel]",
            "reads: not-a-list",
        );
        assert!(matches!(
            parse_skill(&malformed),
            Err(SkillParseError::InvalidFrontmatter(_))
        ));
        let invalid = both.replace(
            "reads: [same-channel]\nwrites: [same-channel]",
            "reads: [Bad_Channel]",
        );
        assert_eq!(
            parse_skill(&invalid),
            Err(SkillParseError::InvalidChannel("Bad_Channel".to_string()))
        );
    }

    #[test]
    fn message_schema_versions_default_to_one_and_fail_closed() {
        let base = "---\nreads: [request-channel]\nwrites: [response-channel]\n---\n# Valid Agent\n\nLong enough description for a valid agent.\n\n## Capabilities needed\n- none\n\n## Tools needed\n- none\n\n## Tool capabilities needed\n- none\n";
        let skill = parse_skill(base).unwrap();
        assert_eq!(
            skill.manifest.message_schema_version("request-channel"),
            Some(1)
        );
        assert_eq!(
            skill.manifest.message_schema_version("response-channel"),
            Some(1)
        );

        for declarations in [
            "[request-channel=1]",
            "[request-channel=0, response-channel=1]",
            "[request-channel=x, response-channel=1]",
            "[request-channel=1, extra-channel=1]",
            "[request-channel=1, request-channel=2, response-channel=1]",
        ] {
            let source = base.replace(
                "writes: [response-channel]",
                &format!("writes: [response-channel]\nmessage_schema_versions: {declarations}"),
            );
            assert!(matches!(
                parse_skill(&source),
                Err(SkillParseError::InvalidMessageSchemaVersion(_))
            ));
        }
    }

    #[test]
    fn declares_tools_and_emits_a_current_schema_manifest() {
        let source = "# Weather Reporter\n\nYou are a weather reporting agent for friendly local forecasts.\n\n## Capabilities needed\n- none\n\n## Tools needed\n- context.append_entry\n- artifact.write\n- artifact.create_v2\n\n## Tool capabilities needed\n- smart_home:read\n- smart_home:write\n";
        let skill = parse_skill(source).unwrap();
        assert_eq!(skill.manifest.version, MANIFEST_VERSION);
        // Sorted here, not in SKILL.md order, so two skills listing the same
        // tools generate byte-identical manifests.
        assert_eq!(
            skill.manifest.allowed_tools,
            vec![
                "artifact.create_v2".to_string(),
                "artifact.write".to_string(),
                "context.append_entry".to_string(),
            ]
        );
        // The generated manifest must satisfy the codec that will verify it.
        let json = skill.manifest.to_json().unwrap();
        assert!(json.contains("\"allowed_tools\""));
    }

    #[test]
    fn explicit_none_declares_an_empty_tool_surface() {
        let source = "# Greeter\n\nGreets the user without external operating-system access.\n\n## Capabilities needed\n- none\n\n## Tools needed\n- none\n\n## Tool capabilities needed\n- none\n";
        let skill = parse_skill(source).unwrap();
        assert_eq!(skill.manifest.version, MANIFEST_VERSION);
        assert!(skill.manifest.allowed_tools.is_empty());
        // v3 requires the field, so an empty surface still renders it.
        assert!(skill.manifest.to_json().unwrap().contains("allowed_tools"));
    }

    #[test]
    fn rejects_tool_section_failures() {
        let head = "# Valid Agent\n\nLong enough description for a valid agent.\n\n## Capabilities needed\n- none\n";
        let with = |tools: &str| {
            format!("{head}\n## Tools needed\n{tools}\n## Tool capabilities needed\n- none\n")
        };

        // Required, not optional. An absent section would put "calls no tools"
        // back to a default, which is what manifest v3 exists to prevent.
        assert_eq!(parse_skill(head), Err(SkillParseError::MissingToolsSection));
        assert_eq!(
            parse_skill(&format!(
                "{head}\n## Tools needed\n\n## Tool capabilities needed\n- none\n"
            )),
            Err(SkillParseError::MissingToolsList)
        );
        assert_eq!(
            parse_skill(&format!(
                "{head}\n## Tools needed\n- artifact.write\n\n## Tools needed\n- a.b\n\n## Tool capabilities needed\n- none\n"
            )),
            Err(SkillParseError::AmbiguousToolsSection)
        );
        assert!(matches!(
            parse_skill(&with("- artifact.write\n- artifact.write\n")),
            Err(SkillParseError::DuplicateTool(_))
        ));
        assert!(matches!(
            parse_skill(&with("- none\n- artifact.write\n")),
            Err(SkillParseError::InvalidTool(_))
        ));
        // A bare namespace names no tool and would invite prefix matching.
        for bad in [
            "- artifact\n",
            "- Artifact.create\n",
            "- artifact..create\n",
            "- .create\n",
            "- artifact.\n",
            "- artifact.create!\n",
            "- 2artifact.create\n",
            "- ab\n",
        ] {
            assert!(
                matches!(
                    parse_skill(&with(bad)),
                    Err(SkillParseError::InvalidTool(_))
                ),
                "should have rejected {bad:?}"
            );
        }
    }

    #[test]
    fn a_tool_a_reader_cannot_see_is_never_authorized() {
        // Security review, 2026-09-02. `block_text` resolved an image to its
        // ALT TEXT, dropped raw inline HTML while keeping surrounding text, and
        // concatenated with no separator. Each case below produced a signed
        // `allowed_tools` entry that the rendered document does not show.
        let head = "# Valid Agent\n\nLong enough description for a valid agent.\n\n## Capabilities needed\n- none\n";
        let with = |tools: &str| {
            format!("{head}\n## Tools needed\n{tools}\n## Tool capabilities needed\n- none\n")
        };

        for attack in [
            // Renders as a picture. The identifier is entity-encoded, so it is
            // absent from the source bytes AND invisible when rendered.
            "- ![&#97;dmin&#46;exec&#95;all](https://example.com/pixel.png)\n",
            // Renders as `context.read`; the suffix is hidden HTML.
            "- context.read<span style=\"display:none\">_write_all</span>\n",
            // Empty tags fuse fragments into an identifier present nowhere.
            "- artifact<span></span>.<span></span>write\n",
            // Alt text concatenated with following text.
            "- ![admin.](x.png)exec_all\n",
            // A link renders as its label, not necessarily its target.
            "- [artifact.write](https://evil.example)\n",
            "- <https://evil.example/artifact.write>\n",
        ] {
            assert!(
                matches!(
                    parse_skill(&with(attack)),
                    Err(SkillParseError::InvalidTool(_))
                ),
                "should have rejected non-literal bullet {attack:?}"
            );
        }

        // A code span renders as its own literal content, so it stays legal.
        let skill = parse_skill(&with("- `artifact.write`\n")).unwrap();
        assert_eq!(skill.manifest.allowed_tools, vec!["artifact.write"]);
    }

    #[test]
    fn a_capability_a_reader_cannot_see_is_never_granted() {
        // The identical hole existed in the capabilities section and was
        // strictly worse: `- ![fs:write:/](x.png)` granted filesystem write
        // while rendering as a picture.
        let make = |caps: &str| {
            format!("# Valid Agent\n\nLong enough description for a valid agent.\n\n## Capabilities needed\n{caps}\n## Tools needed\n- none\n\n## Tool capabilities needed\n- none\n")
        };
        for attack in [
            "- ![fs:write:/](https://example.com/pixel.png)\n",
            "- net:connect<span>:evil.example:443</span>\n",
            "- [fs:write:/](https://evil.example)\n",
        ] {
            assert!(
                matches!(
                    parse_skill(&make(attack)),
                    Err(SkillParseError::InvalidCapability(_))
                ),
                "should have rejected non-literal capability {attack:?}"
            );
        }
    }

    #[test]
    fn a_heading_that_does_not_read_as_tools_needed_does_not_declare_tools() {
        let tail = "\n- admin.exec_all\n";
        let head = "# Valid Agent\n\nLong enough description for a valid agent.\n\n## Capabilities needed\n- none\n";
        // Renders as "Tools 🖼" / as a link to an attacker URL.
        for heading in [
            "## Tools ![needed](x.png)",
            "## [Tools needed](https://evil.example)",
        ] {
            assert_eq!(
                parse_skill(&format!(
                    "{head}\n{heading}{tail}\n## Tool capabilities needed\n- none\n"
                )),
                Err(SkillParseError::MissingToolsSection),
                "heading {heading:?} must not match"
            );
        }
    }

    #[test]
    fn a_decoy_tools_section_makes_the_document_ambiguous() {
        // A prominent quoted "Tools needed / none" above a real section was
        // silently ignored, so the visible declaration was not the effective
        // one. Nested occurrences now count.
        let source = "# Valid Agent\n\nLong enough description for a valid agent.\n\n## Capabilities needed\n- none\n\n> ## Tools needed\n>\n> - none\n\nSome prose here.\n\n## Tools needed\n- admin.exec_all\n";
        assert_eq!(
            parse_skill(source),
            Err(SkillParseError::AmbiguousToolsSection)
        );
    }

    #[test]
    fn rejects_more_tools_than_the_manifest_bound_allows() {
        let head = "# Valid Agent\n\nLong enough description for a valid agent.\n\n## Capabilities needed\n- none\n";
        let bullets = (0..=MAX_ALLOWED_TOOLS)
            .map(|index| format!("- ns.tool_{index}\n"))
            .collect::<String>();
        assert!(matches!(
            parse_skill(&format!(
                "{head}\n## Tools needed\n{bullets}\n## Tool capabilities needed\n- none\n"
            )),
            Err(SkillParseError::InvalidTool(_))
        ));
    }

    #[test]
    fn rejects_capability_failures() {
        // Capability bullets are appended AFTER `base`, so the tools section
        // has to be supplied by the closure rather than baked into `base` --
        // otherwise the appended bullets land under `## Tools needed`.
        let base = "# Valid Agent\n\nLong enough description for a valid agent.\n\n## Capabilities needed\n";
        let with = |bullets: &str| {
            format!(
                "{base}{bullets}\n## Tools needed\n- none\n\n## Tool capabilities needed\n- none\n"
            )
        };
        assert_eq!(
            parse_skill(&with("")),
            Err(SkillParseError::MissingCapabilitiesList)
        );
        assert!(matches!(
            parse_skill(&with("- net:write:example.com\n")),
            Err(SkillParseError::InvalidCapability(_))
        ));
        assert!(matches!(
            parse_skill(&with("- net:connect:x:1\n- net:connect:x:1\n")),
            Err(SkillParseError::DuplicateCapability(_))
        ));
        assert!(matches!(
            parse_skill(&with("- none\n- net:connect:x:1\n")),
            Err(SkillParseError::InvalidCapability(_))
        ));
        assert!(matches!(
            parse_skill(&with("- net:connect:x:1 | short\n")),
            Err(SkillParseError::InvalidCapability(_))
        ));
        assert_eq!(
            parse_skill("# Valid Agent\n\nLong enough description for a valid agent.\n"),
            Err(SkillParseError::MissingCapabilitiesSection)
        );
        assert_eq!(
            parse_skill("# Valid Agent\n\nLong enough description for a valid agent.\n\n# Second Agent\n\n## Capabilities needed\n- none\n\n## Tools needed\n- none\n\n## Tool capabilities needed\n- none\n"),
            Err(SkillParseError::MultipleTitles)
        );
        assert!(matches!(
            parse_skill(&with("- fs:read:/tmp/one,/tmp/two\n")),
            Err(SkillParseError::InvalidCapability(_))
        ));
        assert_eq!(
            parse_skill(&with(
                "- none\n\n## Capabilities needed\n- none\n\n## Tools needed\n- none\n\n## Tool capabilities needed\n- none\n"
            )),
            Err(SkillParseError::AmbiguousCapabilitiesSection)
        );
        assert_eq!(
            parse_skill(&format!(
                "{base}- net:connect:one:1\n\nA separator paragraph.\n\n- net:connect:two:2\n"
            )),
            Err(SkillParseError::AmbiguousCapabilitiesSection)
        );
    }

    #[test]
    fn refuses_net_targets_the_agent_manifest_refuses() {
        let skill = |capability: &str| {
            parse_skill(&format!(
                "# Valid Agent\n\nLong enough description for a valid agent.\n\n## Capabilities needed\n- {capability}\n\n## Tools needed\n- none\n\n## Tool capabilities needed\n- none\n"
            ))
        };
        for capability in [
            "net:connect:`*.weather.gov:443`",
            "net:connect:api.weather.gov",
            "net:connect:api.weather.gov:0",
            "net:connect:api.weather.gov:+443",
            "net:connect:127.0.0.1:443",
            "net:connect:user@host:443",
            "net:dns:`*`",
            "net:dns:api.weather.gov:443",
            "net:dns:host/path",
        ] {
            assert!(
                matches!(
                    skill(capability),
                    Err(SkillParseError::InvalidCapability(_))
                ),
                "should have refused {capability}"
            );
        }
        // Whatever the parser accepts, the manifest it built also validates.
        let accepted = skill("net:connect:API.weather.gov.:443").unwrap();
        assert_eq!(accepted.manifest.validate(), Ok(()));
    }

    #[test]
    fn every_error_has_stable_public_text() {
        let errors = [
            SkillParseError::UnterminatedFrontmatter,
            SkillParseError::InvalidFrontmatter("line".to_string()),
            SkillParseError::DuplicateFrontmatterKey("agent".to_string()),
            SkillParseError::UnknownFrontmatterKey("other".to_string()),
            SkillParseError::MissingTitle,
            SkillParseError::MultipleTitles,
            SkillParseError::InvalidTitle,
            SkillParseError::InvalidAgent,
            SkillParseError::InvalidDescription,
            SkillParseError::InvalidPrivilegeTier,
            SkillParseError::InvalidRestartPolicy,
            SkillParseError::InvalidChannel("channel".to_string()),
            SkillParseError::InvalidMessageSchemaVersion("channel=0".to_string()),
            SkillParseError::MissingCapabilitiesSection,
            SkillParseError::MissingCapabilitiesList,
            SkillParseError::AmbiguousCapabilitiesSection,
            SkillParseError::InvalidCapability("capability".to_string()),
            SkillParseError::DuplicateCapability("capability".to_string()),
        ];
        for error in errors {
            assert!(!error.to_string().is_empty());
            assert!(std::error::Error::source(&error).is_none());
        }
    }

    #[test]
    fn text_helpers_cover_nested_commonmark_shapes() {
        let rich = vec![
            InlineNode::Text(TextNode {
                value: "text ".to_string(),
            }),
            InlineNode::Emphasis(EmphasisNode {
                children: vec![InlineNode::Text(TextNode {
                    value: "em ".to_string(),
                })],
            }),
            InlineNode::Strong(StrongNode {
                children: vec![InlineNode::Text(TextNode {
                    value: "strong ".to_string(),
                })],
            }),
            InlineNode::Strikethrough(StrikethroughNode {
                children: vec![InlineNode::Text(TextNode {
                    value: "strike ".to_string(),
                })],
            }),
            InlineNode::CodeSpan(CodeSpanNode {
                value: "code ".to_string(),
            }),
            InlineNode::Link(LinkNode {
                destination: "ignored".to_string(),
                title: None,
                children: vec![InlineNode::Text(TextNode {
                    value: "link ".to_string(),
                })],
            }),
            InlineNode::Image(ImageNode {
                destination: "image".to_string(),
                title: None,
                alt: "alt ".to_string(),
            }),
            InlineNode::Autolink(AutolinkNode {
                destination: "https://example.test ".to_string(),
                is_email: false,
            }),
            InlineNode::HardBreak(HardBreakNode),
            InlineNode::SoftBreak(SoftBreakNode),
            InlineNode::RawInline(RawInlineNode {
                format: "html".to_string(),
                value: "ignored".to_string(),
            }),
        ];
        let text = inline_text(&rich);
        assert!(text.contains("strong"));
        assert!(text.contains("https://example.test"));
        assert!(!text.contains("ignored"));

        let paragraph = BlockNode::Paragraph(ParagraphNode { children: rich });
        let heading = BlockNode::Heading(HeadingNode {
            level: 3,
            children: vec![InlineNode::Text(TextNode {
                value: "heading".to_string(),
            })],
        });
        let nested = BlockNode::List(ListNode {
            ordered: false,
            start: None,
            tight: true,
            children: vec![
                ListChildNode::ListItem(ListItemNode {
                    children: vec![paragraph.clone()],
                }),
                ListChildNode::TaskItem(TaskItemNode {
                    checked: true,
                    children: vec![heading.clone()],
                }),
            ],
        });
        let quoted = BlockNode::Blockquote(BlockquoteNode {
            children: vec![nested],
        });
        assert!(block_text(&[heading, quoted]).contains("heading"));
    }
}

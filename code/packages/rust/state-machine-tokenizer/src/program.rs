//! The compiled form of an [`EffectfulStateMachine`].
//!
//! `state-machine` describes a tokenizer as one ordered list of transitions,
//! with states and effects named by strings. That is the right *definition*
//! format, but a poor *execution* format: finding the next transition by
//! walking the list costs a thousand string comparisons per input character in
//! the HTML lexer, and interpreting effect names costs dozens more.
//!
//! So the tokenizer compiles the machine once, when it is built:
//!
//! ```text
//!   states   "data", "tag_open", ...   ->  0, 1, 2, ...
//!
//!   dispatch            ASCII input byte
//!                    0    1   ...  '<'  ...  127
//!     state 0      [ t9 | t9 | ... | t3 | ... | t9 ]   each cell is the index
//!     state 1      [ t12| t12| ... | t14| ... | t12]   of the FIRST transition
//!                                                      that matches
//!
//!   effects          "switch_to(rcdata)"   ->  Op::SwitchTo(Ok(17))
//! ```
//!
//! One step is then two array lookups and a `match` on a small enum, and none
//! of it allocates.
//!
//! Non-ASCII input cannot have a column each (there are over a million scalar
//! values), so every state keeps the short list of its transitions that could
//! match one. That list is bounded by the definition, not by the input, so the
//! work per character stays constant.
//!
//! Errors are preserved exactly: an effect naming an unknown action or state
//! still fails only if it is *executed*, with the same message as before.

use std::collections::HashMap;

use state_machine::{EffectfulMatcher, EffectfulStateMachine};

/// Index of a state in [`Program::names`].
pub(crate) type StateId = usize;

/// "No transition" in a dispatch cell.
const NONE: u32 = u32::MAX;

/// Number of dispatch columns: one per ASCII byte.
const ASCII: usize = 128;

/// A state named by an effect. `Err` keeps the unknown name so the error can
/// be reported if, and only if, the effect runs.
pub(crate) type StateRef = Result<StateId, Box<str>>;

/// One portable tokenizer action, parsed from its definition string.
///
/// The variants mirror the action vocabulary listed in the README. `*Lit`
/// variants carry the literal from actions such as `append_comment(--)`.
#[derive(Debug, Clone)]
pub(crate) enum Op {
    AppendTextCurrent,
    AppendTextReplacement,
    AppendAttributeValueReplacement,
    FlushText,
    EmitCurrentAsText,
    CreateStartTag,
    CreateEndTag,
    CreateComment,
    ConvertTemporaryBufferToComment,
    FinalizeProcessingInstructionTarget,
    CreateDoctype,
    AppendTagNameCurrent {
        lowercase: bool,
    },
    AppendTagNameReplacement,
    StartAttribute,
    AppendAttributeNameCurrent {
        lowercase: bool,
    },
    AppendAttributeNameReplacement,
    AppendAttributeValueCurrent,
    CommitAttribute,
    CommitAttributeDedup,
    MarkSelfClosing,
    AppendCommentCurrent {
        lowercase: bool,
    },
    AppendCommentReplacement,
    AppendProcessingInstructionDataCurrent,
    AppendDoctypeNameCurrent {
        lowercase: bool,
    },
    AppendDoctypeNameReplacement,
    SetDoctypePublicIdentifierEmpty,
    AppendDoctypePublicIdentifierCurrent,
    AppendDoctypePublicIdentifierReplacement,
    SetDoctypeSystemIdentifierEmpty,
    AppendDoctypeSystemIdentifierCurrent,
    AppendDoctypeSystemIdentifierReplacement,
    MarkForceQuirks,
    ClearTemporaryBuffer,
    AppendTemporaryBufferCurrent {
        lowercase: bool,
    },
    AppendTemporaryBufferToText,
    AppendTemporaryBufferToAttributeValue,
    AppendNumericReferenceToText,
    AppendNumericReferenceToAttributeValue,
    AppendNamedReferenceToText,
    AppendNamedReferenceToAttributeValue,
    AppendNamedReferenceOrBufferToText,
    AppendNamedReferenceOrBufferToAttributeValue,
    RecoverNamedReferenceToText,
    RecoverNamedReferenceToAttributeValue,
    DiscardCurrentToken,
    SwitchToReturnState,
    SwitchToIfTemporaryBufferEquals {
        value: Box<str>,
        equal: StateRef,
        fallback: StateRef,
    },
    EmitCurrentToken,
    EmitRcdataEndTagOrText,
    EmitRcdataEndTagWithTrailingSolidusOrText,
    EmitRcdataEndTagWithWhitespaceOrText,
    EmitRcdataEndTagWithAttributesOrText,
    EmitEof,
    SetReturnState(StateRef),
    SwitchTo(StateRef),
    AppendTextLit(Box<str>),
    AppendAttributeNameLit(Box<str>),
    AppendAttributeValueLit(Box<str>),
    AppendCommentLit(Box<str>),
    AppendProcessingInstructionDataLit(Box<str>),
    AppendDoctypeNameLit(Box<str>),
    AppendDoctypePublicIdentifierLit(Box<str>),
    AppendDoctypeSystemIdentifierLit(Box<str>),
    AppendTemporaryBufferLit(Box<str>),
    SwitchToIfAppropriateEndTag {
        yes: StateRef,
        no: StateRef,
    },
    ParseErrorIfAppropriateEndTag(Box<str>),
    ParseError(Box<str>),
    Unknown,
}

/// The buffer a self-looping transition copies its input into. A transition of
/// this shape can consume a whole run of characters with one append.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunTarget {
    Text,
    AttributeValue,
    Comment,
    TagName { lowercase: bool },
    AttributeName { lowercase: bool },
}

/// One compiled transition.
#[derive(Debug)]
pub(crate) struct Transition {
    pub(crate) target: StateId,
    pub(crate) consume: bool,
    /// Parsed effects, parallel to `effects`.
    pub(crate) ops: Box<[Op]>,
    /// Original effect strings, for error messages and traces.
    pub(crate) effects: Box<[String]>,
    /// Set when the transition loops on its own state and only copies input.
    pub(crate) run: Option<RunTarget>,
}

/// A transition that may match non-ASCII input.
#[derive(Debug)]
struct WideCandidate {
    matcher: EffectfulMatcher,
    transition: u32,
}

/// Dispatch data for one state.
#[derive(Debug)]
struct State {
    ascii: [u32; ASCII],
    wide: Vec<WideCandidate>,
    end: u32,
    /// Has an `Any`, `OneOf` or `Range` transition. Such a state accepts input
    /// outside the declared alphabet, which changes the error for a miss.
    broad: bool,
}

/// A whole machine, ready to run.
#[derive(Debug)]
pub(crate) struct Program {
    names: Vec<Box<str>>,
    ids: HashMap<Box<str>, StateId>,
    states: Vec<State>,
    pub(crate) transitions: Vec<Transition>,
    alphabet: std::collections::HashSet<String>,
    pub(crate) initial: StateId,
    /// The state the machine was in when it was handed over.
    pub(crate) start: StateId,
    /// Source state and guard name of the first guarded transition, if any.
    /// The table below does not represent guards, so the tokenizer refuses to
    /// run such a machine.
    pub(crate) guarded: Option<(String, String)>,
}

impl Program {
    /// Compile `machine`. Cost is proportional to the size of the definition
    /// (at most 128 cells per transition), never to any input.
    pub(crate) fn compile(machine: &EffectfulStateMachine) -> Self {
        // Sorted, so state numbering does not depend on hash order.
        let mut sorted: Vec<&String> = machine.states().iter().collect();
        sorted.sort();
        let names: Vec<Box<str>> = sorted.iter().map(|name| name.as_str().into()).collect();
        let ids: HashMap<Box<str>, StateId> = names
            .iter()
            .enumerate()
            .map(|(id, name)| (name.clone(), id))
            .collect();
        // `EffectfulStateMachine::new` has checked that the initial, current,
        // source and target states are all declared, so lookups cannot miss.
        let id = |name: &str| ids.get(name).copied().unwrap_or_default();

        let mut states: Vec<State> = names
            .iter()
            .map(|_| State {
                ascii: [NONE; ASCII],
                wide: Vec::new(),
                end: NONE,
                broad: false,
            })
            .collect();

        let mut transitions = Vec::with_capacity(machine.transitions().len());
        for (index, transition) in (0..NONE).zip(machine.transitions()) {
            let source = id(&transition.source);
            let target = id(&transition.target);
            if let Some(state) = states.get_mut(source) {
                state.add(index, &transition.matcher);
            }
            let ops: Box<[Op]> = transition
                .effects
                .iter()
                .map(|effect| parse_op(effect, &ids))
                .collect();
            let run = match (&*ops, source == target && transition.consume) {
                ([Op::AppendTextCurrent], true) => Some(RunTarget::Text),
                ([Op::AppendAttributeValueCurrent], true) => Some(RunTarget::AttributeValue),
                ([Op::AppendCommentCurrent { lowercase: false }], true) => Some(RunTarget::Comment),
                ([Op::AppendTagNameCurrent { lowercase }], true) => Some(RunTarget::TagName {
                    lowercase: *lowercase,
                }),
                ([Op::AppendAttributeNameCurrent { lowercase }], true) => {
                    Some(RunTarget::AttributeName {
                        lowercase: *lowercase,
                    })
                }
                _ => None,
            };
            transitions.push(Transition {
                target,
                consume: transition.consume,
                ops,
                effects: transition.effects.clone().into_boxed_slice(),
                run,
            });
        }

        let initial = id(machine.initial());
        let start = id(machine.current_state());
        Self {
            names,
            ids,
            states,
            transitions,
            alphabet: machine.alphabet().clone(),
            initial,
            start,
            guarded: machine.transitions().iter().find_map(|transition| {
                let guard = transition.guard.clone()?;
                Some((transition.source.clone(), guard))
            }),
        }
    }

    pub(crate) fn id(&self, name: &str) -> Option<StateId> {
        self.ids.get(name).copied()
    }

    pub(crate) fn name(&self, id: StateId) -> &str {
        self.names.get(id).map_or("", |name| name)
    }

    /// The transition for `ch` in `state`, and how many candidates had to be
    /// examined to find it (for the work meter).
    #[inline]
    pub(crate) fn on_char(&self, state: StateId, ch: char) -> (Option<u32>, usize) {
        let Some(state) = self.states.get(state) else {
            return (None, 1);
        };
        let code = u32::from(ch);
        match usize::try_from(code)
            .ok()
            .and_then(|byte| state.ascii.get(byte))
        {
            Some(&cell) => ((cell != NONE).then_some(cell), 1),
            None => {
                let mut examined: usize = 1;
                for candidate in &state.wide {
                    examined = examined.saturating_add(1);
                    if matches_char(&candidate.matcher, ch) {
                        return (Some(candidate.transition), examined);
                    }
                }
                (None, examined)
            }
        }
    }

    pub(crate) fn on_end(&self, state: StateId) -> Option<u32> {
        self.states
            .get(state)
            .map(|state| state.end)
            .filter(|&cell| cell != NONE)
    }

    /// The error for input that no transition matched, worded as
    /// `EffectfulStateMachine::process` words it.
    pub(crate) fn miss(&self, state: StateId, input: Option<char>) -> String {
        let name = self.name(state);
        let Some(ch) = input else {
            return format!("No transition from state '{name}' on EOF");
        };
        let broad = self.states.get(state).is_some_and(|state| state.broad);
        if !broad && !self.alphabet.contains(ch.encode_utf8(&mut [0; 4])) {
            format!("Event '{ch}' is not in the alphabet")
        } else {
            format!("No transition from state '{name}' on '{ch}'")
        }
    }
}

impl State {
    /// Record transition `index`. Transitions are added in definition order
    /// and an already-filled cell is never overwritten, so the first match
    /// wins, as in the linear scan this replaces.
    fn add(&mut self, index: u32, matcher: &EffectfulMatcher) {
        match matcher {
            EffectfulMatcher::End => {
                if self.end == NONE {
                    self.end = index;
                }
                return;
            }
            EffectfulMatcher::Any | EffectfulMatcher::OneOf(_) | EffectfulMatcher::Range { .. } => {
                self.broad = true;
            }
            EffectfulMatcher::Event(_) => {}
        }

        // Fill only the columns this matcher names, so compiling a definition
        // costs its own size rather than 128 tests per transition.
        match matcher {
            EffectfulMatcher::Event(event) => {
                let mut chars = event.chars();
                if let (Some(ch), None) = (chars.next(), chars.next()) {
                    self.claim(ch, index);
                }
            }
            EffectfulMatcher::OneOf(values) => {
                for ch in values.chars() {
                    self.claim(ch, index);
                }
            }
            EffectfulMatcher::Range { start, end } => {
                for byte in 0u8..128 {
                    let ch = char::from(byte);
                    if *start <= ch && ch <= *end {
                        self.claim(ch, index);
                    }
                }
            }
            EffectfulMatcher::Any => {
                for cell in &mut self.ascii {
                    if *cell == NONE {
                        *cell = index;
                    }
                }
            }
            EffectfulMatcher::End => {}
        }

        let wide = match matcher {
            EffectfulMatcher::Event(event) => !event.is_ascii(),
            EffectfulMatcher::OneOf(values) => !values.is_ascii(),
            EffectfulMatcher::Range { end, .. } => !end.is_ascii(),
            EffectfulMatcher::Any => true,
            EffectfulMatcher::End => false,
        };
        // Nothing after an `Any` can ever be reached.
        let shadowed = self
            .wide
            .last()
            .is_some_and(|last| last.matcher == EffectfulMatcher::Any);
        if wide && !shadowed {
            self.wide.push(WideCandidate {
                matcher: matcher.clone(),
                transition: index,
            });
        }
    }
}

impl State {
    /// Give `ch`'s column to transition `index` unless an earlier one has it.
    /// Non-ASCII characters have no column.
    fn claim(&mut self, ch: char, index: u32) {
        let byte = usize::try_from(u32::from(ch)).ok();
        if let Some(cell) = byte.and_then(|byte| self.ascii.get_mut(byte)) {
            if *cell == NONE {
                *cell = index;
            }
        }
    }
}

/// Whether `matcher` accepts the one-character event `ch`.
fn matches_char(matcher: &EffectfulMatcher, ch: char) -> bool {
    match matcher {
        EffectfulMatcher::Event(event) => {
            let mut chars = event.chars();
            chars.next() == Some(ch) && chars.next().is_none()
        }
        EffectfulMatcher::OneOf(values) => values.contains(ch),
        EffectfulMatcher::Range { start, end } => *start <= ch && ch <= *end,
        EffectfulMatcher::Any => true,
        EffectfulMatcher::End => false,
    }
}

/// The text between `prefix` and a closing `)`, trimmed of every repeat of
/// each, as the string interpreter did.
fn argument<'a>(action: &'a str, prefix: &str) -> Option<&'a str> {
    (action.starts_with(prefix) && action.ends_with(')'))
        .then(|| action.trim_start_matches(prefix).trim_end_matches(')'))
}

/// Builds an [`Op`] carrying a literal.
type LiteralOp = fn(Box<str>) -> Op;

/// Parse one effect string. The order of the arms is significant: exact names
/// come before the `name(literal)` forms that would also accept them.
fn parse_op(action: &str, ids: &HashMap<Box<str>, StateId>) -> Op {
    let state =
        |name: &str| -> StateRef { ids.get(name).copied().ok_or_else(|| Box::<str>::from(name)) };
    let exact = match action {
        "append_text(current)" => Some(Op::AppendTextCurrent),
        "append_text_replacement" => Some(Op::AppendTextReplacement),
        "append_attribute_value_replacement" => Some(Op::AppendAttributeValueReplacement),
        "flush_text" => Some(Op::FlushText),
        "emit_current_as_text" => Some(Op::EmitCurrentAsText),
        "create_start_tag" => Some(Op::CreateStartTag),
        "create_end_tag" => Some(Op::CreateEndTag),
        "create_comment" => Some(Op::CreateComment),
        "convert_temporary_buffer_to_comment" => Some(Op::ConvertTemporaryBufferToComment),
        "finalize_processing_instruction_target" => Some(Op::FinalizeProcessingInstructionTarget),
        "create_doctype" => Some(Op::CreateDoctype),
        "append_tag_name(current)" => Some(Op::AppendTagNameCurrent { lowercase: false }),
        "append_tag_name(current_lowercase)" => Some(Op::AppendTagNameCurrent { lowercase: true }),
        "append_tag_name_replacement" => Some(Op::AppendTagNameReplacement),
        "start_attribute" => Some(Op::StartAttribute),
        "append_attribute_name(current)" => {
            Some(Op::AppendAttributeNameCurrent { lowercase: false })
        }
        "append_attribute_name(current_lowercase)" => {
            Some(Op::AppendAttributeNameCurrent { lowercase: true })
        }
        "append_attribute_name_replacement" => Some(Op::AppendAttributeNameReplacement),
        "append_attribute_value(current)" => Some(Op::AppendAttributeValueCurrent),
        "commit_attribute" => Some(Op::CommitAttribute),
        "commit_attribute_dedup" => Some(Op::CommitAttributeDedup),
        "mark_self_closing" => Some(Op::MarkSelfClosing),
        "append_comment(current)" => Some(Op::AppendCommentCurrent { lowercase: false }),
        "append_comment(current_lowercase)" => Some(Op::AppendCommentCurrent { lowercase: true }),
        "append_comment_replacement" => Some(Op::AppendCommentReplacement),
        "append_processing_instruction_data(current)" => {
            Some(Op::AppendProcessingInstructionDataCurrent)
        }
        "append_doctype_name(current)" => Some(Op::AppendDoctypeNameCurrent { lowercase: false }),
        "append_doctype_name(current_lowercase)" => {
            Some(Op::AppendDoctypeNameCurrent { lowercase: true })
        }
        "append_doctype_name_replacement" => Some(Op::AppendDoctypeNameReplacement),
        "set_doctype_public_identifier_empty" => Some(Op::SetDoctypePublicIdentifierEmpty),
        "append_doctype_public_identifier(current)" => {
            Some(Op::AppendDoctypePublicIdentifierCurrent)
        }
        "append_doctype_public_identifier_replacement" => {
            Some(Op::AppendDoctypePublicIdentifierReplacement)
        }
        "set_doctype_system_identifier_empty" => Some(Op::SetDoctypeSystemIdentifierEmpty),
        "append_doctype_system_identifier(current)" => {
            Some(Op::AppendDoctypeSystemIdentifierCurrent)
        }
        "append_doctype_system_identifier_replacement" => {
            Some(Op::AppendDoctypeSystemIdentifierReplacement)
        }
        "mark_force_quirks" => Some(Op::MarkForceQuirks),
        "clear_temporary_buffer" => Some(Op::ClearTemporaryBuffer),
        "append_temporary_buffer(current)" => {
            Some(Op::AppendTemporaryBufferCurrent { lowercase: false })
        }
        "append_temporary_buffer(current_lowercase)" => {
            Some(Op::AppendTemporaryBufferCurrent { lowercase: true })
        }
        "append_temporary_buffer_to_text" => Some(Op::AppendTemporaryBufferToText),
        "append_temporary_buffer_to_attribute_value" => {
            Some(Op::AppendTemporaryBufferToAttributeValue)
        }
        "append_numeric_character_reference_to_text" => Some(Op::AppendNumericReferenceToText),
        "append_numeric_character_reference_to_attribute_value" => {
            Some(Op::AppendNumericReferenceToAttributeValue)
        }
        "append_named_character_reference_to_text" => Some(Op::AppendNamedReferenceToText),
        "append_named_character_reference_to_attribute_value" => {
            Some(Op::AppendNamedReferenceToAttributeValue)
        }
        "append_named_character_reference_or_temporary_buffer_to_text" => {
            Some(Op::AppendNamedReferenceOrBufferToText)
        }
        "append_named_character_reference_or_temporary_buffer_to_attribute_value" => {
            Some(Op::AppendNamedReferenceOrBufferToAttributeValue)
        }
        "recover_named_character_reference_to_text" => Some(Op::RecoverNamedReferenceToText),
        "recover_named_character_reference_to_attribute_value" => {
            Some(Op::RecoverNamedReferenceToAttributeValue)
        }
        "discard_current_token" => Some(Op::DiscardCurrentToken),
        "switch_to_return_state" => Some(Op::SwitchToReturnState),
        _ => None,
    };
    if let Some(op) = exact {
        return op;
    }

    if let Some(arguments) = argument(action, "switch_to_if_temporary_buffer_equals(") {
        let parts: Vec<&str> = arguments.split(',').map(str::trim).collect();
        return match parts.as_slice() {
            [value, equal, fallback] if parts.iter().all(|part| !part.is_empty()) => {
                Op::SwitchToIfTemporaryBufferEquals {
                    value: (*value).into(),
                    equal: state(equal),
                    fallback: state(fallback),
                }
            }
            _ => Op::Unknown,
        };
    }
    match action {
        "emit_current_token" => return Op::EmitCurrentToken,
        "emit_rcdata_end_tag_or_text" => return Op::EmitRcdataEndTagOrText,
        "emit_rcdata_end_tag_with_trailing_solidus_or_text" => {
            return Op::EmitRcdataEndTagWithTrailingSolidusOrText
        }
        "emit_rcdata_end_tag_with_whitespace_or_text" => {
            return Op::EmitRcdataEndTagWithWhitespaceOrText
        }
        "emit_rcdata_end_tag_with_attributes_or_text" => {
            return Op::EmitRcdataEndTagWithAttributesOrText
        }
        "emit(EOF)" => return Op::EmitEof,
        _ => {}
    }
    if let Some(name) = argument(action, "set_return_state(") {
        return Op::SetReturnState(state(name));
    }
    if let Some(name) = argument(action, "switch_to(") {
        return Op::SwitchTo(state(name));
    }
    let literals: [(&str, LiteralOp); 9] = [
        ("append_text(", Op::AppendTextLit),
        ("append_attribute_name(", Op::AppendAttributeNameLit),
        ("append_attribute_value(", Op::AppendAttributeValueLit),
        ("append_comment(", Op::AppendCommentLit),
        (
            "append_processing_instruction_data(",
            Op::AppendProcessingInstructionDataLit,
        ),
        ("append_doctype_name(", Op::AppendDoctypeNameLit),
        (
            "append_doctype_public_identifier(",
            Op::AppendDoctypePublicIdentifierLit,
        ),
        (
            "append_doctype_system_identifier(",
            Op::AppendDoctypeSystemIdentifierLit,
        ),
        ("append_temporary_buffer(", Op::AppendTemporaryBufferLit),
    ];
    for (prefix, build) in literals {
        if let Some(literal) = argument(action, prefix) {
            return build(literal.into());
        }
    }
    // `switch_to_if_appropriate_end_tag(yes, no)`: the HTML text-mode end tag
    // states (RCDATA, RAWTEXT, script data) decide at the first whitespace or
    // `/` after `</name` whether this is a real end tag (the name matches the
    // last start tag) or just text:
    //
    //   <title>a</title >   title = title  -> yes: a tag, keep lexing it
    //   <title>a</tit >     tit != title   -> no:  "</tit " is text
    if let Some(arguments) = argument(action, "switch_to_if_appropriate_end_tag(") {
        let parts: Vec<&str> = arguments.split(',').map(str::trim).collect();
        return match parts.as_slice() {
            [yes, no] if !yes.is_empty() && !no.is_empty() => Op::SwitchToIfAppropriateEndTag {
                yes: state(yes),
                no: state(no),
            },
            _ => Op::Unknown,
        };
    }
    if let Some(code) = argument(action, "parse_error_if_appropriate_end_tag(") {
        return Op::ParseErrorIfAppropriateEndTag(code.into());
    }
    if let Some(code) = argument(action, "parse_error(") {
        return Op::ParseError(code.into());
    }
    Op::Unknown
}

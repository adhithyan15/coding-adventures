# state-machine-tokenizer

Tokenizer profile runtime on top of `state-machine` effectful transducers.

This crate is the first Rust wrapper layer for declarative tokenizer machines.
The core `state-machine` crate executes ordered transitions and emits portable
effect names. This crate interprets those effect names into tokenizer buffers,
tokens, diagnostics, source positions, and traces.

The package does not read TOML, JSON, or any other definition file at runtime.
Production wrappers should link statically generated machine constructors, then
pass the resulting `EffectfulStateMachine` into `Tokenizer::new`.

HTML-specific machine constructors live in `coding-adventures-html-lexer`. This
package stays generic: it interprets lexer actions for any statically linked
machine that uses the portable action vocabulary below.

The current built-in named-character-reference table covers the core HTML
entities plus the classic Latin-1 set. The scanner preserves case, so callers
can model legacy names like `Agrave` separately from `agrave` while still adding
explicit aliases such as `AMP` where the HTML layer needs them.

## Lexer Action Vocabulary

The runtime interprets a bounded portable action vocabulary. Definitions stay
serializable because actions are simple strings, and unknown actions still fail
closed at runtime.

Text buffering:

- `append_text(current)`
- `append_text(literal)`
- `append_text_replacement`
- `flush_text`
- `emit_current_as_text`

Tag tokens:

- `create_start_tag`
- `create_end_tag`
- `append_tag_name(current)`
- `append_tag_name(current_lowercase)`
- `append_tag_name_replacement`
- `start_attribute`
- `append_attribute_name(current)`
- `append_attribute_name(current_lowercase)`
- `append_attribute_name(literal)`
- `append_attribute_name_replacement`
- `append_attribute_value(current)`
- `append_attribute_value(literal)`
- `append_attribute_value_replacement`
- `commit_attribute`
- `commit_attribute_dedup`
- `mark_self_closing`
- `emit_current_token`

Comments and doctypes:

- `create_comment`
- `append_comment(current)`
- `append_comment(current_lowercase)`
- `append_comment(literal)`
- `append_comment_replacement`
- `convert_temporary_buffer_to_comment`
- `create_doctype`
- `append_doctype_name(current)`
- `append_doctype_name(current_lowercase)`
- `append_doctype_name(literal)`
- `append_doctype_name_replacement`
- `set_doctype_public_identifier_empty`
- `append_doctype_public_identifier(current)`
- `append_doctype_public_identifier(literal)`
- `append_doctype_public_identifier_replacement`
- `set_doctype_system_identifier_empty`
- `append_doctype_system_identifier(current)`
- `append_doctype_system_identifier(literal)`
- `append_doctype_system_identifier_replacement`
- `mark_force_quirks`

Processing instructions:

- `finalize_processing_instruction_target`
- `append_processing_instruction_data(current)`
- `append_processing_instruction_data(literal)`

Temporary buffers and controlled state changes:

- `clear_temporary_buffer`
- `append_temporary_buffer(current)`
- `append_temporary_buffer(current_lowercase)`
- `append_temporary_buffer(literal)`
- `append_temporary_buffer_to_text`
- `append_temporary_buffer_to_attribute_value`
- `append_numeric_character_reference_to_text`
- `append_numeric_character_reference_to_attribute_value`
- `append_named_character_reference_to_text`
- `append_named_character_reference_to_attribute_value`
- `append_named_character_reference_or_temporary_buffer_to_text`
- `append_named_character_reference_or_temporary_buffer_to_attribute_value`
- `recover_named_character_reference_to_text`
- `recover_named_character_reference_to_attribute_value`
- `discard_current_token`
- `set_return_state(state)`
- `switch_to(state)`
- `switch_to_if_temporary_buffer_equals(value, equal_state, fallback_state)`
- `switch_to_return_state`
- `emit_rcdata_end_tag_or_text`
- `emit_rcdata_end_tag_with_trailing_solidus_or_text`
- `emit_rcdata_end_tag_with_whitespace_or_text`
- `emit_rcdata_end_tag_with_attributes_or_text`

Diagnostics and stream control:

- `emit(EOF)`
- `parse_error(code)`

It also enforces a per-input step limit so malformed reconsume-style machines
cannot spin forever on one code point.

Named character reference actions consume the longest matching known entity
prefix in text-like contexts and preserve ambiguous ampersands in attribute
contexts when a missing-semicolon reference would be followed by an ASCII
alphanumeric character or `=`.
Missing-semicolon recovery is limited to the WHATWG legacy no-semicolon names;
newer names must include `;` or fall back to a shorter legacy prefix/literal
text instead of being over-accepted.

`commit_attribute_dedup` commits the current attribute only when the current
start tag does not already have an attribute with the same interpreted name. If
there is already a matching attribute, the runtime drops the current attribute
and records a `duplicate-attribute` diagnostic. Definitions that want to keep
duplicates can continue using plain `commit_attribute`.

The runtime also exposes context-seeding helpers such as
`Tokenizer::set_initial_state`, `Tokenizer::set_last_start_tag`,
`Tokenizer::set_current_start_tag` with `StartTagSeed`,
`Tokenizer::set_current_end_tag`, `Tokenizer::set_current_comment`, and
`Tokenizer::set_current_processing_instruction`,
`Tokenizer::set_current_doctype` with `DoctypeSeed`, plus
`Tokenizer::set_temporary_buffer` and `Tokenizer::set_return_state`, so wrapper
packages can execute HTML submodes and continuation states like attribute value
continuation, RCDATA end-tag-name, comment end-dash, character-reference
recovery, or DOCTYPE public identifier continuation without loading definition
files at runtime.

`Tokenizer::drain_positioned_tokens` and `next_positioned_token` pair each
token with the `SourcePosition` where it was emitted. This is intentionally an
emission point rather than a source span: buffered text, character-reference
replacement, and reconsumed input do not always retain a provable lexical
start. Existing `drain_tokens` and `next_token` APIs remain token-only.

Wrapper packages can opt into HTML-style input-stream newline preprocessing
with `Tokenizer::with_normalized_carriage_returns`. That maps CRLF pairs and
bare carriage returns to a single LF before transition matching while keeping
raw byte/scalar offsets moving across skipped LF bytes.

## Tracing

Tracing is off by default. `Tokenizer::new` records nothing per code point, in
this crate or in the wrapped engine, so memory does not grow with the number of
transitions. Ask for a trace when you build the tokenizer:

```rust,ignore
let mut tokenizer = Tokenizer::new(machine).with_tracing();
tokenizer.push("<p>")?;
for entry in tokenizer.trace() {
    // entry.from --entry.input--> entry.to, running entry.actions
}
```

The trace is a window over the most recent transitions, so it is safe to enable
on untrusted input (CWE-770):

| Constructor | `trace()` holds |
|---|---|
| `new(machine)` | nothing |
| `.with_tracing()` | the last `DEFAULT_TRACE_CAPACITY` (65,536) entries |
| `.with_trace_capacity(n)` | the last `n` entries (`0` counts as `1`) |

`discarded_trace_entries()` says how many older entries fell out of the window;
zero means the trace is complete. Internally up to `2n` entries are held. This
bounds the trace only: queued tokens and diagnostics still grow with the input
until you drain or reset them.

## Development

```bash
bash BUILD
```

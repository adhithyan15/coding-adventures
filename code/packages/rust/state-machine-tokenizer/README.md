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

## Counting work

`Tokenizer::with_work_meter` takes a `WorkMeter` that is told how many input
and temporary-buffer bytes were scanned, how many bytes the buffers grew by,
and how many attribute names were compared. Tests use it to show that cost
grows linearly with input without timing anything. Without a meter each point
is one `Option` check. It only sees work that reports to it: a new copy or loop
added elsewhere is invisible to it.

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

## Cost and limits

The input is untrusted, so the work is linear in it (issue #23619):

- `Tokenizer::new` compiles the machine into a per-state dispatch table and
  parsed actions. A step is a couple of lookups and allocates nothing by
  itself; heap use comes from the tokens and diagnostics.
- A transition that loops on its state and only copies input (text, names,
  attribute values, comments) takes a whole run at once when fed a chunk.
  Feeding one character per `push` gives the same result, without runs.
- Compiling costs time proportional to the definition, once per tokenizer. For
  the HTML machine that is about half a millisecond on top of building the
  machine itself, which matters for very small inputs (issue #23697).
- Tracing is off by default. `with_trace(max_entries)` records up to that many
  transitions and counts the rest in `trace_dropped()`.
- `Tokenizer::with_meter` takes a `WorkMeter` that is charged for every unit of
  work; the tests use it to show linear growth without reading a clock.
- `TokenizerLimits`, set with `with_limits`, bounds the stream. By default
  `push` accepts 64 MiB between resets and refuses a chunk past that with
  `TokenizerError::LimitExceeded`, and 4096 diagnostics are kept; the rest are
  counted by `diagnostics_dropped()` and `diagnostic_count(code)`. Decide
  things from the count, never from the stored list.
- Queued tokens are the largest cost that remains (for the HTML machine, up to
  about 350 bytes of heap per input byte on a page of bare `<`). A caller that
  drains tokens as it goes does not hold them.

```rust
use state_machine_tokenizer::{Tokenizer, TokenizerLimits};

let mut tokenizer = Tokenizer::new(machine).with_limits(TokenizerLimits {
    max_input_bytes: 1024 * 1024,
    ..TokenizerLimits::default()
});
```

Weakness classes and their exploit tests are declared in
[`state-machine-tokenizer.hardening.json`](../../../specs/state-machine-tokenizer.hardening.json);
the contract is in
[`state-machine-tokenizer.warrant`](../../../specs/state-machine-tokenizer.warrant).

`tests/differential_test.rs` compares the runtime with the previous one, kept
verbatim in `tests/reference/`, on random machines. It runs fixed seeds in every
test run, and any others on request:

```sh
cargo test --release -p state-machine-tokenizer --test explore -- --from 1000 --count 50
```

## Development

```bash
bash BUILD
```

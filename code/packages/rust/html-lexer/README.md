# coding-adventures-html-lexer

Rust HTML lexer for Venture.

The HTML standard calls this phase tokenization, while this repository uses the
package term **lexer** for source-to-token frontends. This crate is therefore
the Rust HTML lexer package, even when comments or specs reference the WHATWG
HTML tokenizer states by their standard names.

## How it works

The generic `state-machine` crate executes ordered transitions. The
`state-machine-tokenizer` crate owns the portable lexer runtime state: text
buffers, current token construction, diagnostics, source positions, and traces.
This crate owns the HTML-specific state machine and exposes a Rust lexer API.

The TOML files in this package are authoring artifacts. Production code links
checked-in generated Rust modules built to match the output shape of
`state-machine-source-compiler`, so the runtime never loads TOML or JSON.
After editing `html1.lexer.states.toml`, regenerate its module and commit both
(`tests/generated_source_test.rs` fails while they disagree):

```bash
HTML_LEXER_REGENERATE=1 cargo test -p coding-adventures-html-lexer --test generated_source_test
```

`html1.lexer.states.toml` is the current package default and the broader
compatibility floor for Venture's Mosaic-era target: it is not the end state of
the project, but the first real HTML authoring artifact that must keep HTML
1.0-era content working as the lexer grows forward toward newer standards.
The default lexer already resolves the core named character references, the
classic Latin-1 entity set, and the HTML4 symbol/math references including
`alefsym` and `oline`, preserving entity-name case so legacy names such as
`Agrave` and `agrave` remain distinct. It also includes a growing WHATWG
named-reference slice for spacing, invisible operators, punctuation aliases,
and math constants such as `Tab`, `NewLine`, `NoBreak`, `InvisibleTimes`,
`OpenCurlyQuote`, and `DifferentialD`. The same static table now covers a
focused relation/operator slice including equality, tilde, greater-than,
less-than, extended greater/less comparison, precedence/successor, congruence,
similarity, parallel, and negated relation aliases with combining-overlay
replacements, plus arrow and vector aliases such as `LeftArrow`,
`LongRightArrow`, `Map`, `RightDownVectorBar`, `hookleftarrow`,
`nLeftrightarrow`, and `longmapsto`,
along with Greek variant and letter-like aliases such as `varepsilon`,
`varkappa`, `varphi`, `digamma`, `beth`, and `daleth`. It also
includes set, membership, subset, and logic aliases such as `Intersection`,
`Union`, `Element`, `NotElement`, `Subset`, `nsubE`, `sqcup`, and `xwedge`,
plus operator and shape aliases such as `CircleDot`, `ContourIntegral`,
`FilledSmallSquare`, `blacklozenge`, `bigstar`, and `spadesuit`, and angle or
fence aliases such as `angmsd`, `LeftDoubleBracket`, `lobrk`, `OverBrace`, and
`ulcorner`, box-drawing aliases such as `boxH`, `boxVH`, `boxdl`, and `boxvr`,
plus Latin Extended and diacritic aliases such as `Amacr`, `ccaron`, `Lmidot`,
`uring`, and `Zdot`, mathematical alphabet aliases such as `Aopf`, `zopf`,
`Ascr`, `zscr`, `Afr`, and `zfr`, Cyrillic aliases such as `Acy`, `ZHcy`,
`SHCHcy`, `DJcy`, `Ubrcy`, and `yicy`, remaining arrow, vector, and harpoon
aliases such as `DownLeftRightVector`, `Lleftarrow`, `rarrc`, `dHar`, and
`nrarrc`, plus the remaining set algebra aliases such as `bigcap`, `capand`,
`subsetneqq`, `NotSquareSubset`, `sqcaps`, and `xsqcup`, and the remaining
operator/integral aliases such as `Conint`, `bigoplus`, `DotDot`, `ncongdot`,
`qint`, and `timesbar`. The static table now covers every semicolon-terminated
WHATWG named character reference.
Named character reference scanning now follows the longest-prefix shape of the
HTML tokenizer: text and RCDATA recover inputs such as `&copycat` as `©cat`
with a missing-semicolon diagnostic, while attribute values preserve ambiguous
ampersands like `&copycat` literally when the would-be reference is followed by
an ASCII alphanumeric character or `=`.
That missing-semicolon recovery is now constrained to WHATWG's legacy
no-semicolon aliases, so newer names such as `&trade` stay literal without a
terminating semicolon and inputs like `&notin` recover through the shorter
legacy `&not` prefix in text.
Form feed is treated as HTML ASCII whitespace in the generated delimiter
paths, including script double-escape boundaries and semicolonless legacy named
character references.
The Rust HTML wrapper also enables input-stream newline preprocessing, so CRLF
pairs and bare carriage returns are tokenized as LF while source offsets still
advance across the original bytes.
The conformance suite now generates input-stream preprocessing cases across
data, tags, attributes, comments, doctypes, character references, RCDATA,
RAWTEXT, script data, PLAINTEXT, CDATA, and seeded continuation states,
including chunk splits inside CRLF pairs.
It also generates streaming chunk-boundary cases for the same tokenizer surface
area, proving tokens, diagnostics, and diagnostic positions are independent of
where an embedding splits the input stream.
The generated EOF recovery suite covers partial tags, attributes, comments,
bogus comments, doctypes, character references, text modes, and seeded
continuation states so parser-facing recovery stays pinned at stream end.
The generated text-mode delimiter suite pins how RCDATA, RAWTEXT, script data,
escaped script data, and seeded end-tag continuation states distinguish real
matching end tags from literal apparent end tags.
The public wrapper exposes those parser-facing text-mode families through
`HTML_TEXT_MODE_TOKENIZER_STATES`, `HTML_SCRIPT_TOKENIZER_STATES`, and
`HTML_END_TAG_TOKENIZER_STATES`; seeded end-tag continuation tests now enter
the lexer through `HtmlLexContext::end_tag_continuation` and
`create_html_lexer_with_context`, matching the surface a parser or importer
would use.
The same public context surface now exposes comment and character-reference
continuation families through `HTML_COMMENT_TOKENIZER_STATES`,
`HTML_CHARACTER_REFERENCE_TOKENIZER_STATES`, and
`HTML_CHARACTER_REFERENCE_RETURN_STATES`, and the generated boundary,
input-stream, EOF, and markup-declaration fixtures build their seeded lexers
through the typed `HtmlLexContext` constructors.
The normalized html5lib smoke importer follows that same wrapper path for
default-lexer cases: seeded start-tag, end-tag, comment, DOCTYPE, and
character-reference continuations now enter through the public typed
constructors instead of test-local context field assembly.
The generated WHATWG lexer runners share the same test-only assertion helpers,
so boundary fixtures compare token text, attributes, doctypes, coalesced text
recovery, and diagnostic codes through one normalization path.
Those helpers also own the repeated case description, push, and finish checks
for generated boundary and recovery fixtures, keeping each runner focused on
the lexer context it seeds.
The same helper module centralizes generated suite metadata guards for format,
description, case-count floor, and sentinel case IDs.
The fixture generator scripts also share JSON fixture IO helpers, so `--check`
mode, stale-file diagnostics, sorted output, and UTF-8 preservation stay
consistent across generated WHATWG fixtures.
The generated text-mode boundary suite drills into parser-seeded RCDATA,
RAWTEXT, and PLAINTEXT state boundaries: less-than recovery, end-tag-open/name
continuations, NULL replacement, EOF literal recovery, and PLAINTEXT markup
preservation.
The generated attribute boundary suite adds seeded start-tag continuation
coverage for before-attribute-name, attribute-name, after-attribute-name,
before-attribute-value, quoted/unquoted value, after-quoted-value, and
self-closing states.
The generated markup declaration suite pins comment, bogus-comment, DOCTYPE,
default HTML CDATA-looking bogus-comment recovery, explicit seeded CDATA
continuation, and seeded declaration continuation behavior.
The generated comment boundary suite then drills into the states after comment
dispatch: less-than/bang nested-comment recovery, pending dash and end-bang
handling, bogus comments, EOF, NULL replacement, and seeded continuation
contexts.
The generated attribute-edge suite pins quoted/unquoted values, duplicate
attributes, missing-whitespace recovery, NULL replacement, self-closing
delimiters, unexpected solidus recovery, and end-tag attribute diagnostics.
The generated tag-open recovery suite pins ordinary tags, ASCII casing, tag
whitespace, invalid openers, NULL replacement in tag names, and EOF
partial-token drops.
The generated DOCTYPE boundary suite pins the focused states after
`<!DOCTYPE` dispatch: name whitespace, PUBLIC/SYSTEM identifier recovery,
force-quirks transitions, EOF, NULL replacement, and seeded continuation
contexts.
Numeric character references report invalid-code-point diagnostics and recover
with the HTML replacement/remapping rules for null, surrogate, out-of-range,
noncharacter, and Windows-1252 control references.
Digitless numeric references such as `&#;` and `&#x;` stay literal while
reporting `absence-of-digits-in-numeric-character-reference`.
Duplicate attributes recover with HTML semantics: the first attribute value is
kept, later attributes with the same interpreted name are dropped, and a
`duplicate-attribute` diagnostic is recorded.
Unexpected solidus recovery inside start tags now reconsumes in
`before_attribute_name`, so malformed inputs such as `<img/ src=x>` skip the
space normally and continue parsing later attributes instead of folding the
separator into an attribute name.
Unexpected characters immediately after quoted attribute values use the same
reconsume path, so jammed attributes such as `href="x"title=y` still recover
while `=` and NULL characters receive their normal attribute-name diagnostics.
Unquoted attribute values also preserve spec-defined unexpected characters
such as `"`, `'`, `<`, `=`, and `` ` `` while reporting
`unexpected-character-in-unquoted-attribute-value`, including when the first
value character appears immediately after `=`.
Solidus characters inside unquoted attribute values stay in the value, so
URL-like markup such as `href=http://example.test/path` is not mistaken for a
self-closing tag transition.
EOF inside ordinary start/end tag construction now reports the relevant
EOF-in-tag diagnostic and drops the incomplete token instead of handing a
partial tag to the future parser.
The same partial-token drop now applies when EOF arrives inside an attribute
character-reference substate, including named and numeric references.
NULL characters in RCDATA/RAWTEXT/PLAINTEXT/CDATA/script data, script
escaped/double-escaped states, and attribute values recover by reporting
`unexpected-null-character` and appending U+FFFD. In the data state the NULL is
reported and passed through unchanged, as WHATWG requires, so a consumer must
be ready to see U+0000 in text. (WHATWG also passes it through inside CDATA
sections; this lexer does not yet.)
Tag names and attribute names now use the same recovery shape, so a raw NULL in
markup names becomes U+FFFD and records `unexpected-null-character` instead of
leaking the raw code point into emitted tokens.
Unexpected quote and less-than characters in attribute names are preserved in
the emitted name while reporting `unexpected-character-in-attribute-name`,
including before, during, and after attribute-name parsing.
Comments and bogus comments also replace raw NULL characters with U+FFFD while
recording `unexpected-null-character`, including dash-sensitive comment end
substates that must preserve their pending `-` or `--` text first.
DOCTYPE names and quoted public/system identifiers use the same replacement
path, so legacy declarations with embedded NULLs still emit structured
DOCTYPE tokens with U+FFFD in the affected field.
Comment tokenization includes the standard start-dash recovery cases for empty
HTML comments such as `<!-->` and `<!--->`, while still preserving normal
Mosaic-era `<!--note-->` comments. Nested-looking `<!--` sequences inside an
open comment remain literal comment data and surface a recoverable
`nested-comment` diagnostic. Comment endings also recover from `--!>` with an
`incorrectly-closed-comment` diagnostic while preserving non-closing `--!` text.
Processing-instruction-looking markup such as `<?xml ...?>` now follows HTML
bogus-comment recovery instead of being mistaken for a start tag, preserving
legacy document prologs without polluting the tag stream. EOF in that bogus
comment recovery emits the recovered comment without adding an unrelated
`eof-in-comment` diagnostic.
Malformed markup declarations such as `<!foo>` also recover as bogus comments
and report `incorrectly-opened-comment`, matching the tokenizer error shape the
future parser will rely on for compatibility diagnostics. That recovery
reconsumes the first non-matching byte in bogus-comment state, so empty
declarations such as `<!>` emit an empty comment and return to normal data
lexing, and EOF after `<!` emits the same empty bogus-comment recovery instead
of preserving the opener as text. One-dash declaration openers such as `<!->`
and `<!-x>` use that same bogus-comment recovery instead of being mistaken for
normal empty-comment syntax. Malformed `<![CDATA` opener recovery also replaces
embedded NULL characters with U+FFFD before continuing in bogus-comment state.
The tag-open states now only begin normal tags when the next character is an
ASCII letter; stray less-than signs such as `a < b` remain text, and malformed
end-tag openers such as `</3>` recover as bogus comments with a tokenizer
diagnostic. A raw NULL after `<` follows the same invalid tag-open recovery
before data-state NULL replacement, so both diagnostics are preserved while the
text becomes `<` plus U+FFFD.
DOCTYPE tokenization reports missing names and marks force-quirks mode for
inputs such as `<!DOCTYPE>` and `<!DOCTYPE >`, and EOF recovery after a name
or inside the `DOCTYPE` keyword emits a force-quirks token. Malformed
`DOCTYPE` keyword text also marks force-quirks mode. Mosaic-era `PUBLIC` and
`SYSTEM` identifiers are preserved on emitted DOCTYPE tokens, so legacy
declarations such as `<!DOCTYPE html PUBLIC "...">` keep the information the
future tree-construction/parser layer will need for compatibility decisions.
DOCTYPE system-identifier recovery marks force-quirks mode for missing
identifiers and EOF, while unexpected trailing junk after a closed identifier
reports a diagnostic without forcing quirks mode. PUBLIC/SYSTEM declarations
also report the current recovery diagnostics for missing whitespace, missing
identifier quotes, abrupt identifier termination, and EOF around quoted
identifier boundaries while preserving any recoverable public/system identifier
text. Bogus DOCTYPE recovery ignores embedded NULL characters after reporting
`unexpected-null-character`, matching the tokenizer's discard-oriented bogus
DOCTYPE state.
The generated HTML1 machine also exposes `RCDATA`, `RAWTEXT`, `PLAINTEXT`,
`CDATA section`, `script_data`, `script_data_escaped`,
`script_data_escaped_dash`, `script_data_escaped_dash_dash`,
`script_data_escaped_less_than_sign`, `script_data_double_escaped`,
`script_data_double_escaped_dash`, `script_data_double_escaped_dash_dash`, and
`script_data_double_escaped_less_than_sign` entry states for parser-controlled
tokenizer submodes, plus intermediate RCDATA/RAWTEXT less-than and end-tag-open
states, CDATA bracket/end states, and script less-than, end-tag-open,
end-tag-name/whitespace/attributes/self-closing continuation states,
escape-start, escaped end-tag-open/name/whitespace/attributes/self-closing
continuations, and double-escape start/end states used by html5lib/WPT-style
tokenizer fixtures. Default HTML data-state `<![CDATA[` reports
`cdata-in-html-content` and recovers as a bogus comment; foreign-content CDATA
is exercised through the explicit seeded CDATA context so a future parser can
opt into that tokenizer subflow only after confirming the namespace context.
The public Rust API now wraps those parser-controlled entry states in
`HtmlTokenizerState` and `HtmlLexContext`, including an element-to-context map
for `title`, `textarea`, raw-text elements, `script`, and `plaintext`. A
scripting-aware variant lets the parser decide whether `noscript` enters
RAWTEXT or stays ordinary markup. That lets the parser request a statically
linked lexer in the right tokenizer mode without depending on generated
machine-state strings. Parsers that keep one lexer alive can call
`apply_html_lex_context` to move that lexer between data state, text-mode
states, and seeded end-tag continuation states while clearing stale
last-start-tag, current-token, and temporary-buffer context.
The same typed context layer now covers seeded comment continuation states,
including comment start/dash, less-than/bang/dash substates, end-dash/end-bang,
and bogus-comment recovery. This lets html5lib-style importer cases resume
comment tokenization with an in-progress comment token instead of treating those
states as runtime gaps.
It also covers text/RCDATA character-reference continuation states. A seeded
temporary buffer plus return state lets importer and parser-adapter fixtures
resume named, numeric, decimal, and hexadecimal reference recovery without
depending on raw generated machine internals.
DOCTYPE continuation states are also exposed through the same typed layer. A
seeded `DoctypeSeed` carries the partial name, public identifier, system
identifier, and force-quirks flag so importer and parser-adapter tests can
resume keyword, name, public/system identifier, trailing-junk, and bogus
DOCTYPE recovery paths without relying on raw generated state strings.
Foreign-content CDATA is exposed as an explicit
`HtmlLexContext::cdata_section()` helper rather than as an element-name mapping,
so future SVG/MathML tree-construction logic can opt into CDATA only after it
has confirmed the parser context.
Script escaped and double-escaped substates are exposed through
`HtmlLexContext::script_substate(...)`, giving parser and conformance callers a
typed way to seed those script tokenizer subflows without raw machine-state
strings. The accepted script entry states are also available as
`HTML_SCRIPT_TOKENIZER_STATES`, and `HtmlTokenizerState::is_script_substate()`
lets parser adapters validate user-selected fragment contexts before seeding a
lexer.
Generic start-tag and attribute continuation states are exposed the same way:
`HtmlLexContext::start_tag_continuation(...)` accepts a `StartTagSeed` so
parser adapters and html5lib-style importers can resume `tag name`,
`before/after attribute name`, quoted/unquoted attribute value, and
self-closing start-tag states through the public wrapper. The accepted seeded
start-tag states are available as `HTML_START_TAG_TOKENIZER_STATES`, and
`HtmlTokenizerState::requires_start_tag_seed()` keeps validation in one place.
For importers and parser fragment APIs that need to enumerate the whole
supported surface, `HTML_TOKENIZER_STATES` lists every parser-facing tokenizer
entry state and `HTML_FRAGMENT_TOKENIZER_STATES` lists the non-data fragment
states accepted by the wrapper. `HtmlTokenizerState::is_fragment_state()` keeps
that validation centralized in the lexer package. Code that starts from
generated machine-state identifiers or html5lib fixture labels can use
`HtmlTokenizerState::from_machine_state(...)`,
`HtmlTokenizerState::from_fragment_machine_state(...)`, or
`HtmlTokenizerState::from_html5lib_state(...)` to round-trip back to the typed
API without copying raw state strings.
`html-skeleton.lexer.states.toml` remains in the crate as a smaller bootstrap
machine for comparisons and narrow debugging.

## Conformance

Repo-native conformance fixtures live under
[`tests/fixtures`](tests/fixtures).
They use a documented JSON schema that Rust tests load with `include_str!`, so
the test corpus is checked in and shared while production code still links only
static Rust modules.

Today the package carries these fixture suites:

- `html-skeleton.json` for narrow bootstrap regression coverage
- `html1.json` for the current Mosaic-era compatibility floor
- generated WHATWG conformance slices for named references, numeric
  references, input-stream preprocessing, chunk-boundary invariance, EOF
  recovery, text-mode delimiters, markup declarations, and focused tokenizer
  boundary states

The checked-in `whatwg-entities.json` fixture is generated from the HTML
Standard's `entities.json` table and is exercised directly by Rust tests across
data, attribute, and RCDATA tokenizer contexts. Regenerate or check it with:

```bash
curl -L https://html.spec.whatwg.org/entities.json -o /tmp/entities.json
python3 code/packages/rust/html-lexer/tests/fixtures/generate_whatwg_entities_fixture.py \
  /tmp/entities.json
python3 code/packages/rust/html-lexer/tests/fixtures/generate_whatwg_entities_fixture.py \
  /tmp/entities.json --check
```

The checked-in `whatwg-numeric-references.json` fixture exercises the finite
edge classes of the HTML numeric character reference algorithm: null, controls,
Windows-1252 control remaps, surrogates, noncharacters, scalar boundaries, and
outside-range values. Regenerate or check it with:

```bash
python3 code/packages/rust/html-lexer/tests/fixtures/generate_whatwg_numeric_references_fixture.py
python3 code/packages/rust/html-lexer/tests/fixtures/generate_whatwg_numeric_references_fixture.py \
  --check
```

The checked-in `whatwg-character-reference-boundaries.json` fixture exercises
text, attribute, RCDATA, and seeded continuation boundary recovery around named
and numeric character references. Regenerate or check it with:

```bash
python3 code/packages/rust/html-lexer/tests/fixtures/generate_whatwg_character_reference_boundaries_fixture.py
python3 code/packages/rust/html-lexer/tests/fixtures/generate_whatwg_character_reference_boundaries_fixture.py \
  --check
```

The checked-in `whatwg-markup-declarations.json` fixture exercises comment,
bogus-comment, CDATA-looking declaration, DOCTYPE, and seeded declaration
continuation recovery. Regenerate or check it with:

```bash
python3 code/packages/rust/html-lexer/tests/fixtures/generate_whatwg_markup_declarations_fixture.py
python3 code/packages/rust/html-lexer/tests/fixtures/generate_whatwg_markup_declarations_fixture.py \
  --check
```

The checked-in `whatwg-comment-boundaries.json` fixture exercises the focused
comment and bogus-comment continuation states after markup declaration
dispatch. Regenerate or check it with:

```bash
python3 code/packages/rust/html-lexer/tests/fixtures/generate_whatwg_comment_boundaries_fixture.py
python3 code/packages/rust/html-lexer/tests/fixtures/generate_whatwg_comment_boundaries_fixture.py \
  --check
```

The checked-in `whatwg-script-escape-boundaries.json` fixture exercises
script-data escaped and double-escaped tokenizer boundary recovery, including
escape start/end delimiters, EOF diagnostics, NULL replacement, and seeded
continuation states. Regenerate or check it with:

```bash
python3 code/packages/rust/html-lexer/tests/fixtures/generate_whatwg_script_escape_boundaries_fixture.py
python3 code/packages/rust/html-lexer/tests/fixtures/generate_whatwg_script_escape_boundaries_fixture.py \
  --check
```

The checked-in `whatwg-text-mode-boundaries.json` fixture exercises
parser-seeded RCDATA, RAWTEXT, and PLAINTEXT tokenizer boundaries, including
less-than and end-tag-open continuation states, seeded end-tag-name delimiters,
NULL replacement, EOF recovery, character-reference differences, and
PLAINTEXT literal markup. Regenerate or check it with:

```bash
python3 code/packages/rust/html-lexer/tests/fixtures/generate_whatwg_text_mode_boundaries_fixture.py
python3 code/packages/rust/html-lexer/tests/fixtures/generate_whatwg_text_mode_boundaries_fixture.py \
  --check
```

The checked-in `whatwg-attribute-boundaries.json` fixture exercises seeded
start-tag attribute continuation states through `HtmlLexContext`, including
current-attribute recovery, quoted and unquoted value completion, NULL
replacement, EOF diagnostics, missing-whitespace recovery, and self-closing
boundaries. Regenerate or check it with:

```bash
python3 code/packages/rust/html-lexer/tests/fixtures/generate_whatwg_attribute_boundaries_fixture.py
python3 code/packages/rust/html-lexer/tests/fixtures/generate_whatwg_attribute_boundaries_fixture.py \
  --check
```

The checked-in `whatwg-cdata-boundaries.json` fixture exercises parser-controlled
foreign-content CDATA section boundaries, including `]]>` delimiter recovery,
NULL replacement, EOF recovery, HTML-content bogus-comment recovery, and seeded
bracket/end states. Regenerate or check it with:

```bash
python3 code/packages/rust/html-lexer/tests/fixtures/generate_whatwg_cdata_boundaries_fixture.py
python3 code/packages/rust/html-lexer/tests/fixtures/generate_whatwg_cdata_boundaries_fixture.py \
  --check
```

There is also an `upstream-html5lib-smoke.test` file that mirrors the raw
html5lib tokenizer JSON shape in a small supported subset. The Rust test
harness now targets a checked-in generated `html5lib-smoke.json` corpus, which
is produced by `tests/fixtures/normalize_html5lib_fixtures.py` from that raw
upstream-style file. This makes the future WPT/html5lib import path concrete
without coupling the shared harness to upstream file formats or requiring raw
fixture normalization logic to live forever inside the Rust tests.

The normalized corpus now carries optional tokenizer-context metadata such as
`initial_state`, `last_start_tag`, and seeded current-token data, so upstream
RCDATA, RAWTEXT, PLAINTEXT, CDATA section, comment, start-tag,
character-reference, and DOCTYPE continuation states, script data, script data
escaped/dash/less-than/end-tag-open substates, and script data
double-escaped/dash/less-than substates can already live in the shared Venture
fixture format. Current Rust conformance tests now seed that context into the
generated lexer so non-data-state cases execute through the same static Rust
wrapper as the data-state corpus.
The importer also expands supported multi-state html5lib entries into stable
per-state Venture cases and now covers intermediate text-like states such as
RCDATA/RAWTEXT less-than and end-tag-open, CDATA bracket/end, script less-than
and end-tag-open, script escape-start, script escaped end-tag-open, and script
double-escape start/end. End-tag-open fixtures now cover matching tags,
mismatched tags that must remain literal text, EOF recovery that preserves the
pending `</`, and matching end-tag diagnostics for whitespace, attributes, and
trailing solidus. Comment continuation fixtures cover seeded body, pending dash,
pending bang, nested-comment, abrupt-close, and bogus-comment recovery paths.
Character-reference continuation fixtures cover seeded named and numeric
buffers returning to both data and RCDATA.
DOCTYPE continuation fixtures cover keyword/name continuation, public/system
identifier accumulation, missing-whitespace diagnostics, and bogus-doctype
force-quirks preservation.

The intended WHATWG/WPT path is to normalize upstream tokenizer cases into this
same schema rather than teaching the Rust harness to parse raw upstream files
directly. That gives us a clean expansion path from the HTML 1.x floor toward
the living standard without reopening the runtime trust boundary.

## html5lib conformance and known gaps

`tests/html5lib_tokenizer_conformance_test.rs` runs the upstream html5lib
tokenizer suite (vendored in
[`tests/fixtures/html5lib-tests`](tests/fixtures/html5lib-tests)): 7,042 runs,
of which 269 do not pass yet. They are listed, grouped by cause, in
[`expected-failures.txt`](tests/fixtures/html5lib-tests/expected-failures.txt).
The list can only shrink: each line records whether tokens or only error codes
are wrong (with a fingerprint of the wrong tokens), and its length must equal
`MAX_EXPECTED_FAILURES`. The main gaps are:

- input-stream errors for control characters and noncharacters are not
  reported;
- EOF inside a CDATA section is not reported;
- some parse errors use non-WHATWG names or arrive in a different order;
- `<!doc>` and similar abandoned `DOCTYPE` keywords upper-case the comment
  text, and `<!----!` at end of input yields the wrong comment.

Error line and column are not compared.

## Things a consumer must know

- **Raw text is not automatic.** `lex_html` stays in the data state after
  `<script>` or `<style>`, so their content is tokenized as markup. A consumer
  that renders or filters tokens must apply
  `HtmlLexContext::for_element_text` after each start tag.
- **Limits and tracing.** Tracing is off unless you ask for it, and input and
  kept diagnostics are bounded; see "Performance and tracing" below.
- **Stack.** Building a lexer needs a large fixed stack frame (under 1 MiB in a
  debug build, under 256 KiB in release). Lexing itself does not recurse.
- **`&str` only.** Input is valid UTF-8, so a lone surrogate can only arrive as
  a numeric reference, which becomes U+FFFD. Decode bytes before calling in.

## Usage

```rust
use coding_adventures_html_lexer::{lex_html, Token};

let tokens = lex_html("<p>Hello</p>").unwrap();

assert_eq!(
    tokens,
    vec![
        Token::StartTag { name: "p".into(), attributes: vec![], self_closing: false },
        Token::Text("Hello".into()),
        Token::EndTag { name: "p".into() },
        Token::Eof,
    ]
);
```

Parser-controlled fragments can seed the same static lexer with a typed
tokenizer context:

```rust
use coding_adventures_html_lexer::{lex_html_fragment, HtmlLexContext, Token};

let context = HtmlLexContext::for_element_text("title").unwrap();
let tokens = lex_html_fragment("Tom &amp; Jerry</title>", &context).unwrap();

assert_eq!(tokens[0], Token::Text("Tom & Jerry".into()));
```

## Performance and tracing

Tokenizing is linear in the input. Tracing is off unless requested with
`with_trace(max_entries)`. Feeding large chunks to `push` is fastest, because
runs of text are then taken in one step. A lexer
accepts 64 MiB of input and keeps 4096 diagnostics unless `with_limits` says
otherwise. See
[`state-machine-tokenizer`](../state-machine-tokenizer/README.md) and the
measured comparison with `html5ever` in
[`html-lexer.perf.json`](../../../specs/html-lexer.perf.json).

## Development

```bash
bash BUILD
```

# MD04 — Mermaid to Diagram IR JSON bridge

## Purpose

[MD03](MD03-static-responsive-diagrams.md) requires an explicit, versioned,
validated bridge between our Rust Mermaid engine and the TypeScript static
diagram pipeline (`diagram-ir` -> `diagram-layout-graph` -> `diagram-to-paint`
-> `paint-vm-svg`). This document specifies that bridge's **first slice**: a
pure Rust library and a thin CLI that turn Mermaid `flowchart`/`graph` and
`stateDiagram` source into a JSON document shaped like the TypeScript
`GraphDiagram`, or into a structured, bounded diagnostic.

This is tracked by [issue #21036](https://github.com/adhithyan15/coding-adventures/issues/21036)
(step 2: "select/version an explicit Rust-engine-to-web bridge; qualify one real
flowchart family"). It is a contract for the transport. It does **not** certify
SVG output, accessibility, fonts or mobile behaviour; see
[Downstream requirements](#downstream-requirements-still-owed-by-md03).

Why JSON over the Rust IR and not a TypeScript Mermaid parser: the owner
direction is that the sites dogfood *our* parser and layout. The issue audit
also rules out a small unrelated parser. The Rust `diagram-ir` has no `serde`
derives and several fields (`Markdown` spans, shapes, icons, links) that the TS
IR lacks, so the bridge owns an explicit mapping instead of leaking Rust enum
names or `Debug` output across the language boundary.

## Components

| Piece | Location | Authority |
|-------|----------|-----------|
| Library `mermaid-diagram-ir-json` | `code/packages/rust/mermaid-diagram-ir-json` | none: `&str` in, `String` out |
| CLI `mermaid-to-diagram-ir` | `code/programs/rust/mermaid-to-diagram-ir` | stdin/one named file read, stdout write |

The library takes no ambient host authority (CLAUDE.md rules 16-19): no
filesystem, clock, environment, randomness, process or network access. It does
not touch the process-global panic hook. The CLI is the application boundary and
is the only place with host I/O. Both ship a `required_capabilities.json`.

```text
Mermaid text --(CLI reads bytes)--> convert(&str, &Bounds)
     -> detect family -> parse (mermaid-parser, panic-contained)
     -> validate + map to wire model -> deterministic JSON text
     -> (CLI writes stdout, sets exit code)
```

## Result envelope

Every invocation that gets as far as reading input produces exactly one JSON
object (never partial output, never more than one document):

```json
{
  "schema_version": 1,
  "bridge": { "name": "mermaid-diagram-ir-json", "version": "0.1.0" },
  "parser": { "name": "mermaid-parser", "version": "0.172.0", "mermaid_compat": "11.16.1" },
  "source": { "bytes": 31, "sha256": "<64 lowercase hex>" },
  "status": "ok" | "unsupported" | "error",
  ...status-specific members...
}
```

* `schema_version` is an integer. Any change that removes or re-types a member,
  or changes the meaning of a value, increments it. Additive optional members do
  not. A consumer rejects an unknown `schema_version`.
* `bridge.version` is the crate version; `parser.version` is
  `mermaid_parser::VERSION`; `parser.mermaid_compat` is
  `MERMAID_COMPATIBILITY_BASELINE`. They participate in the consumer's build
  identity (MD03: "source, options, engine/bridge versions ... participate in
  build identity").
* `source.sha256` is the SHA-256 of the exact input bytes (lowercase hex,
  computed with the in-repo `sha256` crate). It is omitted only when the input
  exceeded `max_input_bytes` (the bridge refuses to spend work on it).
* Member order is fixed (the order shown). Output is compact UTF-8 JSON with no
  insignificant whitespace and one trailing `\n`; `--pretty` (CLI) is only for
  humans and is equally deterministic.

### `status: "ok"`

```json
"family": "flowchart" | "state",
"diagram": { ...GraphDiagram wire object... }
```

### `status: "unsupported"`

A *recognised* Mermaid header whose family is outside this slice. Not an error
in the input; the consumer chooses the fallback (escaped source in preview, hard
failure in a release build configured to require diagrams, per MD03).

```json
"family": "sequence",
"reason": "family_not_supported",
"supported_families": ["flowchart", "state"]
```

`family` is the parser's `canonical_id()`. Detection only: the bridge does not
parse an unsupported family at all, so a hostile sequence diagram costs nothing.

### `status: "error"`

```json
"error": {
  "code": "parse_error",
  "message": "missing node id",
  "span": { "line": 3, "column": 7 },
  "bound": { "name": "max_nodes", "limit": 500, "actual": 501 }
}
```

`span` is present when the position is known; `bound` only for `bound_exceeded`.
Lines and columns are 1-based, as reported by the parser (columns count
characters of the line). Messages are plain data written by the bridge or the
parser; they may quote source fragments, so a consumer escapes them like any
other string.

| `code` | Meaning | `span` |
|--------|---------|--------|
| `input_too_large` | input exceeds `max_input_bytes`; nothing was parsed | no |
| `invalid_input` | input contains a character that cannot appear in XML 1.0 text (C0 controls other than TAB/LF/CR, U+FFFE, U+FFFF) | yes (first offender) |
| `unknown_diagram_type` | first keyword is not a Mermaid header | yes |
| `parse_error` | the parser returned `ParseError` | yes |
| `parser_rejected` | the parser panicked on syntax it cannot lex; the panic is contained (`catch_unwind`) and reported | yes when the panic text carries `L:C` |
| `unsupported_syntax` | input parsed but only by mis-reading syntax outside the subset (see below) | no |
| `unsupported_feature` | the IR carries a feature the wire format deliberately does not transport (links) | no |
| `invalid_value` | a style/identifier/label value failed validation | no |
| `invalid_reference` | an edge or group references an unknown id, ids repeat, or groups cycle | no |
| `bound_exceeded` | a structural bound was crossed | no |

A parser panic is a **defect or an unsupported construct**, never a crash of the
consumer: it must surface as `parser_rejected`. (The current flowchart lexer
panics on `-.->`, `-- text -->`, `[(..)]`, `classDef`, etc.; see
[Known parser limits](#known-parser-limits).)

## Bounds

All bounds are fields of `Bounds` and are checked **before** the work they
protect where possible. Exceeding any bound yields `bound_exceeded` (or
`input_too_large`); the bridge never truncates and never emits a prefix.

| Bound | Default | Checked |
|-------|---------|---------|
| `max_input_bytes` | 65 536 | before hashing and parsing |
| `max_nodes` | 500 | after parsing |
| `max_edges` | 1 000 | after parsing |
| `max_groups` | 128 | after parsing |
| `max_label_chars` | 500 (Unicode scalar values, every label/title/id-like string) | after parsing |
| `max_id_bytes` | 128 | after parsing |
| `max_nesting_depth` | 8 (group depth; a top-level group is depth 1) | after parsing |
| `max_output_bytes` | 4 194 304 | after serialising |

"Just at the limit" passes; one over fails. The parser enforces its own
recursion cap (128), which surfaces as `parse_error`. Bounds apply to the IR the
parser produced, not to guessed source structure, so a parser that expands
syntax is still bounded.

## Wire model: `diagram`

The `diagram` object is shaped like the TypeScript `GraphDiagram` in
`code/packages/typescript/diagram-ir/src/index.ts`. Inside `diagram`, member
names are **camelCase exactly as in the TS IR**; extension members that TS lacks
are additive and optional. (Envelope members are snake_case.)

```ts
interface WireDiagram {          // assignable to TS GraphDiagram (kind: "graph")
  kind: "graph";
  direction: "tb" | "bt" | "lr" | "rl";
  title?: string;                // TS: title
  nodes: WireNode[];             // parser order
  edges: WireEdge[];             // parser order
  groups?: WireGroup[];          // EXTENSION: TS has no subgraphs; parser order
  hideEmptyDescriptions?: boolean;   // EXTENSION
  requestedWidth?: number;           // EXTENSION
  accessibility?: { title?: string; description?: string };  // EXTENSION
}
interface WireNode {
  id: string;
  label: { text: string; markdown?: string; spans?: {text:string;bold:boolean;italic:boolean}[] };
  shape?: "rect" | "rounded_rect" | "ellipse" | "diamond";   // TS-compatible, lossy
  sourceShape?: string;          // EXTENSION: full Rust shape, snake_case
  style?: WireStyle;
  styleExtra?: { strokeDash?: number[]; fontWeight?: number; fontItalic?: boolean; fontFamily?: string };
  classes?: string[];            // EXTENSION
  icon?: string;                 // EXTENSION
}
interface WireEdge {
  id?: string;
  from: { node: string };        // may name a group id (see references)
  to: { node: string };
  label?: WireLabel;
  kind: "directed" | "undirected";   // TS-compatible, lossy
  sourceKind: "directed" | "bidirectional" | "undirected" | "note_association"; // EXTENSION
  style?: WireStyle;
  styleExtra?: ...;
}
interface WireGroup {
  id: string; label: WireLabel; parentId?: string; nodeIds: string[];
  regions?: string[][]; direction?: Direction; style?: WireStyle; styleExtra?: ...;
}
type WireStyle = { fill?: string; stroke?: string; strokeWidth?: number;
                   textColor?: string; fontSize?: number; cornerRadius?: number };
```

Optional members are **omitted**, never `null`. Empty `classes`, `groups`,
`regions`, `spans` are omitted. `nodes`, `edges` are always present (possibly
empty).

### Rust IR to TS IR mapping

| Rust `diagram_ir` | Wire / TS | Notes |
|-------------------|-----------|-------|
| `GraphDiagram` | `kind: "graph"` | constant |
| `DiagramDirection::{Tb,Bt,Lr,Rl}` | `"tb" "bt" "lr" "rl"` | exact |
| `title: Option<String>` | `title` | omitted when `None` |
| `GraphNode.id` | `id` | validated (see Strings) |
| `GraphNode.label` | `label.text` (+ `markdown`, `spans` extensions) | `DiagramLabel` |
| `GraphNode.shape: Option<DiagramShape>` | `shape`, `sourceShape` | see shape table |
| `GraphNode.style` | `style` (TS subset) + `styleExtra` | see style |
| `GraphNode.classes` | `classes` | extension |
| `GraphNode.icon` | `icon` | extension, validated string |
| `GraphEdge.from/to: String` | `from: {node}`, `to: {node}` | |
| `GraphEdge.label` | `label` | |
| `GraphEdge.kind: EdgeKind` | `kind`, `sourceKind` | see edge table |
| `GraphEdge.style` | `style` + `styleExtra` | |
| `GraphEdge.id` | `id` | |
| `GraphGroup` | `groups[]` | extension; TS has no subgraphs |
| `hide_empty_descriptions`, `requested_width` | extension members | |
| `accessibility_title/description` | `accessibility` | extension |
| `GraphDiagram.links` | **rejected** `unsupported_feature` | never transported |

**Shapes.** TS accepts `rect | rounded_rect | ellipse | diamond`. The four map
1:1 (`Rect`, `RoundedRect`, `Ellipse`, `Diamond`). Every other Rust shape
(`Note`, `Bar`, `Stadium`, `Cylinder`, ...) maps to `shape: "rect"` with
`sourceShape` carrying its snake_case name (`note`, `bar`, ...) so the consumer
can special-case it later without a schema bump. `None` omits both. Today the
flowchart parser emits `rect`, `rounded_rect`, `ellipse`, `diamond` or no shape; the
state parser also emits `bar` (fork/join) and `note`, and empty-label `ellipse`
nodes for `[*]`.

**Edge kinds.** `Directed -> "directed"`; `Undirected -> "undirected"`;
`Bidirectional -> "directed"` (lossy: arrowhead at both ends is only in
`sourceKind`); `NoteAssociation -> "undirected"`. `sourceKind` is always set.

**Styles.** TS style members map by name (`stroke_width -> strokeWidth`,
`text_color -> textColor`, `font_size -> fontSize`, `corner_radius ->
cornerRadius`). Rust-only members (`stroke_dash`, `font_weight`, `font_italic`,
`font_family`) move to `styleExtra`. `style`/`styleExtra` are omitted when empty.

### Gaps (Rust IR vs TS IR)

These are gaps the *next slice* must handle or extend the TS IR for:

1. **No subgraphs in TS.** Rust `groups` (state composite states, with
   `nodeIds`, `regions`) have no TS counterpart; `diagram-layout-graph` ignores
   them. Until it learns groups, composite states render as flat nodes, and
   edges whose endpoint is a *group id* (the state parser emits
   `Idle --> Busy` where `Busy` is a composite state and not in `nodes`)
   reference an id that is not a TS node. The bridge validates such ids against
   `nodes UNION groups` and flags them with the group's existence only; the TS
   consumer must either synthesise a node for each group or add group support.
2. **Shapes**: TS has 4, Rust ~50. See above.
3. **Edge ends**: no marker/arrowhead model in TS; `bidirectional`,
   `note_association` are lossy in `kind`.
4. **Pseudo-states.** The state parser lowers `[*]` to `Ellipse` nodes with an
   empty label and ids like `__state_start_0`, `__state_end_1`,
   `__state_note_0`. There is no explicit role field in the Rust IR, so the wire
   cannot distinguish start from end. Follow-up: add a role to the Rust IR (a
   parser change) rather than parsing ids in the bridge.
5. **Style members** TS lacks (`strokeDash`, weight, italic, family).
6. **Labels**: TS label is `{text}`; Markdown spans are extension data.
7. **`classes`**: TS has none; the state parser resolves `classDef` into
   `style` directly, so `classes` is usually empty.
8. **Links/callbacks**: rejected, not transported.
9. **Title/accessibility**: state preserves the parser's fields; flowchart now
   accepts single-line `accTitle:` and `accDescr:` statements and transports
   them through the same typed `accessibility` extension. Values must be
   non-empty; each declaration may appear at most once.

## Strings, security, validation

Labels and ids are **data**. The bridge performs no HTML interpretation, no
Markdown rendering, no entity decoding and no escaping beyond JSON.

* The JSON is always valid UTF-8 JSON. In addition to the mandatory JSON
  escapes, the serializer escapes `<`, `>`, `&`, U+007F-U+009F, U+2028, U+2029
  and bidirectional controls (U+200E, U+200F, U+202A-U+202E, U+2066-U+2069) as
  `\uXXXX`. The decoded value is unchanged; the effect is that the text is safe
  to embed in an HTML `<script type="application/json">` block and that
  invisible directionality characters are visible when the JSON is reviewed.
* A string containing `<script>` or `javascript:` is carried verbatim as a
  string. Consumers **must** XML-escape when emitting SVG text and must never
  inject label text into markup or attribute values unescaped.
* Input text containing characters illegal in XML 1.0 is rejected up front
  (`invalid_input`), because no SVG consumer can represent them.
* Every string (labels, ids, titles, class names, icon) is bounded by
  `max_label_chars`/`max_id_bytes`.
* Style values flow into SVG attributes, so they are allow-listed:
  colours are `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa` or a CSS keyword of ASCII
  letters (max 32); `fontFamily` is ASCII letters, digits, space, `-`, `_`, `,`
  and `'` (max 128, no `url(`/`;`/`:`/`(`); numbers must be finite and within
  `0..=10000`. A failure is `invalid_value` for the whole document, not a
  dropped member (never partial output).
* Node ids must be unique among nodes and group ids among groups; every edge endpoint,
  group `nodeIds` entry and `parentId` must resolve; group parent chains must be
  acyclic. Otherwise `invalid_reference`.

### Known parser limits

The flowchart parser (`parse_to_diagram`) understands header, four shapes
(`[]`, `()`, `(())`, `{}`), `-->` and `---` with an optional `|label|`, and
single-line `accTitle:` / `accDescr:` metadata. Multiline accessibility
descriptions remain unsupported in flowcharts.
`subgraph ... end`, `classDef`, `style`, `class`, `linkStyle`, `click`,
`direction` are **not** implemented, and the parser does not reject some of
them: it reads `subgraph` and `end` as ordinary node ids. The bridge therefore
rejects a flowchart whose node ids are one of those reserved words with
`unsupported_syntax`. Other unsupported constructs panic the lexer and surface
as `parser_rejected`. Some are still misread without any signal and the bridge
cannot detect them from the IR alone: for example stadium `A([text])` becomes a
rounded node labelled `[text]`, and quoted labels keep their quotes. These are
parser fixes (DG04), listed here so the evidence is not mistaken for coverage. The state parser is richer (composite states, notes,
choice/fork, `classDef`). Widening flowchart coverage is parser work tracked
under DG04/#21036 step 4, not bridge work, and requires no schema change.

## Determinism

The same input bytes and `Bounds` produce byte-identical output, within and
across processes and platforms. No timestamps, paths, hostnames, random ids or
hash-map iteration order appear in output. Node, edge and group order is the
parser's emission order (itself deterministic: vectors, not maps). Floating
point numbers are written with Rust's shortest round-trip decimal form without
exponent; non-finite values are `invalid_value`.

## Invoking from Forme (later; out of scope to wire now)

Forme's build-time diagram provider (MD03 pipeline) calls the bridge through an
injected provider interface, with the process boundary at the application
edge: either a prebuilt `mermaid-to-diagram-ir` binary pinned by digest (preferred
for CI and local builds without a Rust toolchain) or a `cargo run --release -p
mermaid-to-diagram-ir` step. The provider grants exactly: spawn of that one
executable, and writing the source to its stdin (no filesystem scope). The CLI
contract:

```text
mermaid-to-diagram-ir [--pretty] [FILE]     # FILE omitted or "-": stdin
stdout: one JSON envelope.   stderr: usage/I/O diagnostics only.
exit 0 ok | 1 error | 2 unsupported | 64 usage | 74 I/O (stdin/file unreadable or not UTF-8)
```

The CLI reads at most `max_input_bytes + 1` bytes; for an oversized input
`source.bytes` is therefore a lower bound (`max_input_bytes + 1` or a few more
after lossy decoding), not the true size. The envelope is written for exit codes 0, 1 and 2; for 64/74 stdout is empty. The
consumer validates `schema_version`, then validates the document again against
the TS types and bounds before layout; it treats a non-zero exit with an
unparsable stdout as `error`.

## Evidence in this slice

Golden JSON for flowchart and state inputs, byte-for-byte determinism (same
process and separate CLI processes), a test for each bound at limit-1, limit and
limit+1, parser-panic containment, unsupported families, malformed input with
spans, and hostile labels (HTML/script text, control characters, bidi and very
long Unicode) carried as plain data. A dependency-free Node script
(`mermaid-diagram-ir-json/ts-check/verify-golden.mjs`) checks every golden
against the TS `GraphDiagram` shape (allowed shapes, kinds, `{node}` endpoints,
reference integrity). It is run manually; wiring it into a TS package's test
suite is part of the consumer slice.

## Downstream requirements still owed by MD03

Not delivered here and not to be claimed as passing:

* TS consumer: validate the JSON, build `GraphDiagram`, run
  `diagram-layout-graph` (which needs groups and the extra shapes/edge ends) and
  `diagram-to-paint`.
* Text and fonts: measured, qualified fonts or outlines; native glyph IDs are not
  Unicode; preserve source labels for accessibility.
* SVG: restricted dialect, a sanitizer/validator (no scripts, event attributes,
  `foreignObject`, external references), deterministic per-occurrence ID
  namespacing and reference checks, output byte bounds.
* Figure: caption, accessible name/description, a textual relationship summary,
  escaped-source fallback; build identity including bridge/parser versions.
* Responsive evidence: 320/360/390/768/1280 viewports, light/dark, JS disabled,
  geometry assertions in a real browser, wide/tall/dense/RTL/hostile cases.
* Property tests and recorded fuzz cases for the bridge itself, and the
  capability static-analysis/sandbox gates ([VER00 §8](VER00-verified-shipping-program.md)).

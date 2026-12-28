# BR03 — A tree builder built the way the HTML specification is written

**Status:** in progress (2026-09-26): steps 1 to 4 done (every insertion
mode, foreign content, fragments), and `html-lexer` ends raw-text elements
where WHATWG does; 2,645 of 2,655 corpus cases pass, including
`template.dat:124`. The 10 failures are all outside the crate: 6 scripted
cases and 4 `<selectedcontent>` (§5's closing notes). This is BR02 phase P2.

**Builds on:** [BR02 — Venture completion roadmap](BR02-venture-completion-roadmap.md)
§2 and §4 P2. It depends on the P1 work: the scripted-case fakes are gone
(#16010), expected failures are declared, every unflagged case runs in both
scripting modes (#16017), the last upstream case is imported (#16031), and CI
re-audits against upstream (#16036).

---

## 1. The problem

`html-parser`'s tree builder (`src/lib.rs`, about 63,000 lines) produces the
expected tree for 2,647 of 2,655 corpus cases. It is not built the way the
WHATWG specification describes tree construction:

- There is **no insertion-mode state machine.** State is about thirty booleans
  and side lists (`explicit_body_end_seen`,
  `anchors_below_closed_formatting_markers`, …). The specification's 21
  insertion modes are recovered from combinations of them.
- The **stack of open elements** is a list of index paths into an owned tree,
  and there is no list of active formatting elements as the specification
  defines it.
- **Post-parse repair passes** reshape the finished tree to match particular
  corpus shapes (`repair_table_cell_fostered_nobr_adoption`), and
  `normalize_document_shell` rebuilds html/head/body afterwards. A second
  such pass, which recognised a test input's text, was removed on 2026-12-28
  (BR02 §3), so `tricky01.dat:8` is now a declared expected failure.
- **Fragment parsing** marks its context element with a synthetic
  `data-venture-fragment-context` attribute inside the document.

So the corpus mostly passes, but there is no evidence of correctness on input
outside it. Apart from the 6 scripted cases, the cases it fails,
`template.dat:124` (`</form>` in a template-context fragment) and
`tricky01.dat:8` (misnested `<font>` around tables), are the kind a specification-shaped builder gets right by
construction.

## 2. Decision: a new crate, not an in-place rewrite

**`html-tree-builder`** is a new crate that implements WHATWG HTML §13.2.4 to
§13.2.6 directly, driven by the existing `html-lexer`. It lives beside
`html-parser` until it is at least as correct, then replaces its tree builder.

An in-place rewrite of a 63,000-line file would leave the parser broken for
the whole rewrite, and it would make "is it better?" hard to measure. A new
crate can be measured against the same corpus from its first day, and the old
builder keeps serving Venture until the new one wins.

## 3. Shape of the new crate

Each specification concept is a named type. The code follows the
specification's order and section numbers, so a reader can hold the two side
by side.

| specification | type or function |
|---|---|
| §13.2.4.1 insertion mode | `enum InsertionMode { Initial, BeforeHtml, BeforeHead, InHead, InHeadNoscript, AfterHead, InBody, Text, InTable, InTableText, InCaption, InColumnGroup, InTableBody, InRow, InCell, InTemplate, AfterBody, InFrameset, AfterFrameset, AfterAfterBody, AfterAfterFrameset }` |
| §13.2.4.1 original insertion mode, stack of template insertion modes | fields on `TreeBuilder` |
| §13.2.4.2 stack of open elements | `OpenElements` over `NodeId`s, with the scope predicates (default, list-item, button and table scope) |
| §13.2.4.3 list of active formatting elements | `ActiveFormatting` with markers, the Noah's Ark clause, reconstruction |
| §13.2.4.4 element pointers | `head_element`, `form_element` |
| §13.2.4.5 other state | `scripting`, `frameset_ok`, `foster_parenting` |
| §13.2.6 tree construction dispatcher | `fn dispatch(&mut self, token)`: HTML content versus foreign content |
| §13.2.6.4.x one rule per mode | `fn in_body(&mut self, token)`, … one function per mode |
| §13.2.6.4.7 adoption agency algorithm | `fn adoption_agency(&mut self, subject)`, written as the specification's numbered steps |
| §13.4 parsing HTML fragments | a real context element and a `template` mode stack; no synthetic attribute |

- **The tree:** an arena of nodes with parent links (`NodeId`), because
  foster parenting, the adoption agency and reparenting need parents. It
  converts to today's `dom_core::Document` at the end, so callers do not
  change. BR02 P4 later makes the arena the real DOM.
- **The tokenizer:** the tree builder sets the tokenizer's state when the
  specification says so (RCDATA, RAWTEXT, script data, PLAINTEXT, and CDATA in
  foreign content), using `HtmlLexContext` as `html-parser` does today.
- **Parse errors:** each rule reports the specification's error code where it
  names one, with the token's position, so BR02 P2's "errors compared by code
  and position" can start here.
- **The current specification, not a remembered one.** When `<select>`
  became customizable (2025) the "in select" and "in select in table" modes
  and "select scope" were removed; `select`, `option`, `optgroup`, `hr` and
  `input` are now handled by the "in body" rules, and `select` bounds the
  default scope. The html5lib corpus follows the current text, and so does
  this crate. Section numbers in the code are the current ones (§13.2.6.4.16
  is "in template").
- **Resource limits** sit on top of the specification, each reported as a
  diagnostic, none reached by any corpus case: output depth 512 (Blink's
  figure), enforced where the tree leaves the arena so no construction path
  can exceed it; 512 open elements (a start tag finding the stack full closes
  the current node first), which keeps every stack walk bounded and parse time
  linear; and 64 active formatting elements after the last marker (the Noah's
  Ark clause only removes identical entries, so distinct attributes otherwise
  amplify input quadratically).
- **No test input is recognised anywhere** (BR02 §3). A case the builder does
  not pass is a declared expected failure with its reason.

## 4. Measuring it

- The crate runs the **same corpus** (`html5lib-tree-construction-smoke.dat`)
  through the same harness, in both scripting modes, against its **own**
  expected-failure list. The list starts as "everything" and may only shrink;
  it is the progress bar.
- **Differential testing** runs both builders over the corpus and over
  generated inputs, and reports every tree where they disagree. html5ever is
  added as a development-only oracle (never a runtime dependency) to decide
  which side is right when the two builders disagree.
- The **switch-over gate:** the new builder passes every case the old one
  passes, plus `template.dat:124`, in both scripting modes, and produces no
  diagnostics the old one does not.

## 5. Order of work

1. Crate skeleton: arena tree, `OpenElements`, `ActiveFormatting`, the
   dispatcher, and every insertion mode outside tables: `Initial` through
   `AfterHead`, `InHeadNoscript`, `InBody` with formatting elements, the
   adoption agency algorithm and select, `Text`, `InTemplate`, `AfterBody`, the
   frameset modes and the after-after modes. Harness plus expected-failure
   list. A token that reaches a mode not yet written is handled by the
   `InBody` rules and reported as a `tree-builder-mode-not-implemented`
   diagnostic.
2. Tables: `InTable` through `InCell`, foster parenting, `InTableText`.
3. Foreign content: SVG and MathML adjustments, integration points, CDATA.
4. Fragment parsing (§13.4).
5. Errors by code and position.
6. The switch: `html-parser` delegates tree construction to the new crate. Its
   repair passes, `normalize_document_shell` and the synthetic fragment
   attribute are deleted.

Work outside this crate that the corpus exposes:

- **Script-data tokenization** (fixed). `html-lexer` used to decide whether
  `</script` was a real end tag only at `>`, so `</script ` followed by end of
  file, `</script/ >`, and `</script>` after `<!--</scrip ` came out as text.
  It now decides at the first whitespace or `/`, as the specification does
  (F08, conditional state switches), and those 31 cases pass. `html-parser`
  still rescans script text in its tree builder (`rfind_script_end_marker`),
  which step 6 deletes.
- **`<selectedcontent>`** mirrors the selected `<option>` through DOM
  insertion steps, not tree construction. It arrives with BR02 P4 (a real
  DOM).

Each step is its own PR and shrinks the expected-failure list.

## 6. What this does not decide

- Streaming or incremental parsing and `document.write` (BR02 P9, with the JS
  engine).
- Byte decoding (BR02 P3).
- Whether `html-parser` keeps its name once it becomes a thin wrapper over
  `html-lexer` and `html-tree-builder`.

## 7. Resource limits, in both parsers

Page markup is hostile input. Both `html-parser`, which Venture uses today, and
`html-tree-builder`, which is to replace it, bound what one page can make them
spend. The HTML standard allows implementations to impose such limits.

| limit | default | past it |
|---|---|---|
| input, in **decoded** UTF-8 bytes (`source.len()`) | 64 MiB | a typed `InputTooLarge` error before anything is parsed |
| depth of the element tree (`html` is 1) | 512, as in Blink | `html-parser`: the document ends there; `html-tree-builder`: deeper elements become siblings, in document order |
| stored diagnostics, lexer and parser each | 4,096 | counted in `diagnostics_dropped` / `lexer_diagnostics_dropped`; `html-parser`'s `tree-depth-limit` is stored anyway |
| bytes the tree construction copies (`max_copy_bytes`) | 8 MiB | no further reconstruction or `<selectedcontent>` copy; a copy the tree surgery needs has no attributes; one diagnostic |

The input limit applies to the decoded text because that is what a parser is
handed; the limit on raw response bytes belongs to the fetcher. The two differ:
a lossy UTF-8 decode turns each invalid byte into three bytes, so a body under
the fetch limit can decode past the parser's and be refused.

Depth rules:

- In `html-parser` the document ends at the limit. A start tag that could put
  an element deeper than the limit is not inserted, and every later token but
  end-of-file is ignored, with one `tree-depth-limit` diagnostic giving the
  position. The same holds for `</br>`, and `</p>` with no open paragraph,
  which insert an element. A parser fed again afterwards stays ended.
- The diagnostic is guaranteed: whenever `html-parser` ends a document, the
  parser diagnostics hold exactly one `tree-depth-limit`, even if
  `max_diagnostics` was already reached (it is then stored on top of the limit,
  so the list holds at most one entry more). Its absence means the parser did
  not end the document.
- The document can end well short of the limit. What is counted is the open
  elements (or the current element's depth, if greater), one for each of `html`
  and `body` not yet made, the table sections a tag implies (up to two), the
  pending formatting elements (up to 64, whether or not the new element reopens
  them) and one for the new element. So the tree can end 64 or more levels
  short. The open elements can also be many more than the levels of the tree,
  because content moved out in front of a table stays above the table on the
  stack but sits beside it in the tree: repeating `<table><div>` ends the
  document with the tree about half as deep as the limit. The only promise
  about depth is that the tree is never deeper than the limit.
- A tree that is too deep anyway, built by a caller or left by a tree repair,
  is cut at the first element past the limit in document order: that element
  and everything after it are removed. In the parser this is a
  `tree-depth-limit` too. The copy of the selected option in a
  `<selectedcontent>` is cut the same way inside itself; that shortens only the
  copy and is not reported. The browser projections cut a too-deep tree a
  caller passes to them in the same way, and record no diagnostic for it.
- Nothing is moved or left out singly, so what remains keeps its ancestors.
  Content past the depth limit is not moved out of a disabled `fieldset`,
  `template` or `datalist`, and script text stays script text. What remains is
  the parse of a prefix of the page, `<selectedcontent>` copies aside. That is
  not the same as the start of the whole page's tree: later markup, such as a
  formatting end tag, can rearrange earlier content, and past the cut it is
  never read.
- `html-tree-builder` still places deeper elements as siblings, so it does not
  have this property.
- `html-parser` lets a caller lower the depth limit but not raise it, and
  `html-tree-builder` fixes it: recursive walks over the result, here and
  downstream, rely on it.
- The parser's own walks must fit a 1 MiB stack in a debug build at this depth.
  Walks over a caller's tree must not recurse, or must bound the tree first.
- `html-parser` also bounds the stack of open elements to the same number,
  which bounds what each later token costs.
- `html-parser` reconstructs at most the 64 innermost pending formatting
  elements, so that elements do not grow with the product of formatting tags
  and blocks (CWE-776). The standard's Noah's Ark clause limits identical
  entries only; this is a deliberate departure.
- Both parsers bound the bytes they copy, because a ceiling on the number of
  entries does not bound their attributes (CWE-776). `html-parser` also
  charges foster-parented formatting and `<selectedcontent>` contents. Both
  are deliberate departures.

The browser projections of `html-parser` write what elements refer to, and the
text below each element, into their records. Each projection bounds that:

| what is repeated | bound | past it |
|---|---|---|
| a datalist's options | shared by the controls that name it; a list inside another datalist is charged before it is built | the nested list is empty |
| the base URL and target | charged for every reference, head elements and `imagesrcset` candidates included, before anything is resolved | relative URLs stay unresolved |
| labels, referenced text, form attributes, output lists | 8 MiB budget; each reference may copy 256 bytes uncharged | the copy is left out |
| fieldsets of a control (those around it with the same form owner) and the control lists of nested fieldsets | the same budget | the lists are empty |
| a control's id, name and type in each label | one shared copy per control | |
| an `optgroup` label in each option | the same budget | a prefix of at most 256 bytes |
| a value under each further `itemprop` name | the same budget | left out, never shortened |
| what an `itemref` target says, itself and below, in each item that names it, with the base URL for each URL there | the same budget | the item takes no further referenced properties |
| handlers that context menu and fullscreen records take from another record with the same element and id, and the classes and role fullscreen takes with them | the same budget | left out; the record keeps what is its own |
| the authored role a text entry's record takes from the element with its id | the same budget | left out |
| a table's id and caption in each cell | the same budget | left out |
| records derived from a form's controls, which repeat the form's attributes | the same budget | left out; the controls themselves are all kept |
| a form's submitter ids in each control's validation record | the same budget | the lists are empty |
| the text of an `option`, `textarea` or `output` that holds another of these | a separate 8 MiB budget | empty, with `form-value-unavailable` |
| other text read a second time, and all other text below an element that has element children | eight times the tree's size, then a second 8 MiB budget | a short prefix is kept |

Drag and drop, scroll, input planning, clipboard, selection and composition
records also take handlers from another record. Those are filtered to the names
each kind of record reads and copied without a charge: the name sets are fixed
and an element writes each attribute once, so each copy has a bounded length. A
long matched list is reduced to those names once, however many records share
it.

A repeat is charged before it is made, so a refused one is never built.
Every refusal is reported as `projection-copy-limit`. The first read of the
text of an element with no element children is free: that is the text's own
copy. The projections take a parsed `Document`, not the options it was parsed
with, so they use the default sizes whatever `max_copy_bytes` the caller chose.

Form values are never shortened, because a shortened value would be submitted
as if it were the page's own. The text of an `option`, `textarea` or `output`
is that element's and is given whole and free, unless another such element is
inside it. A page that reports `form-value-unavailable` must not have its forms
submitted: `browser-form-submission` refuses. Where a relative action or a
target was left unresolved, it resolves them from the page's `<base>` itself.
Text that is only shown (labels, summaries, headings, accessible names) may be
a prefix.

The standard's own rules remove some repetition at the source: a `details` is
summarised by its own `summary` child, a `fieldset` named by its own `legend`
child, a `table` captioned by its own `caption` child, and a `select` lists no
options of a `select` nested inside it.

Spans are clamped as the standard clamps them: `colspan` and `span` to
1..=1000 and `rowspan` to at most 65534, read by its rules for numbers and
with saturating arithmetic. The columns that earlier rows still take are kept
as ranges, so what that costs does not follow the value of a span. The table
projection does not model row groups: a `rowspan` of zero counts as one, and a
cell's rows are not cut off at the end of its group. The `rowspan` and
`colspan` strings in the records are as the page wrote them, so a consumer
must apply its own limits.

What this bounds is memory, as a constant times the input plus a constant. The
constant factor is large. Uncharged are one copy of the text, the allowance,
and up to 256 bytes for each copy, so a page of many tiny references can hold
some hundreds of times its size; and a computed value is written into a fixed
number of records and derived records (about a dozen for a form control)
without a charge for each. A property test nests every element name, and the
pairs the collectors search between, around one large string and checks every
projection's string bytes against a fixed multiple of the page. It reads the
pages it generates, not all pages: record counts, vector overhead and shapes it
does not generate are not covered by it.

Records are joined through maps and sets built once per projection, and the
control model and submission planner look those joins up the same way. Time is
still not bounded as tightly as memory, and is not claimed as discharged. What
is bounded here is the parser, its projections and those joins. Paths in other
crates (the control model, layout, focus and access handling) are outside this
change and tracked separately; this section does not claim there are none. The
superlinear paths this work leaves in the parser and its projections, and in
the control model's direction handling, are:

- With hundreds of elements open, each token costs tree construction time in
  proportion to the depth: linear in the input, but with a large constant,
  since the scope questions are asked of the whole stack and not cached.
  Tree construction may have other superlinear paths below the depth limit;
  this list is not a claim that there are none.
- Some projection collectors walk a subtree once for each enclosing element
  that asks: the searches for a first heading or labelable descendant, the
  control lists of nested fieldsets, the reading of nested `select`s, the
  measuring of nested `itemref` targets, and the text of nested elements that
  choose their direction from it. Time grows with the input times the
  depth limit.
- A table cell with a `rowspan` costs up to its clamped width in column
  ranges: linear in the input, with a large constant.

That list comes from reading the code and from
`browser-form-submission/examples/scaling_probe.rs`, which prints how each
step's time grows over the page shapes it builds. Neither proves there is no
other path, and the list is not one for other crates.

After the tokenizer refuses input with `LimitExceeded`, it refuses every later
chunk until `reset`, so the token stream never has a hole.

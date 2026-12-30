- **Fixed (security): authored text can no longer forge a runtime placeholder
  (#22266; CWE-79, CWE-83, CWE-1336).** The `--emit-project` runtime read its
  template back from `root.innerHTML`. The browser decodes `&#123;` to `{`,
  so a string literal such as `"{{{title}}}"`, escaped correctly at compile
  time, came back as a raw-HTML placeholder, and the `title` slot was spliced
  in unescaped. In Chromium, a `<img onerror>` slot value then ran. Changes:
  - `main.js` now receives the template as a JSON string from the emitter
    (`const template = …;`). The DOM is never read back.
  - The escapers escape `{` and `}` everywhere, so `escape_mustache_braces`
    is no longer the only guard. `escape_html_attr` also escapes `>` and `'`,
    so a value in a `<!-- mosaic-if when="…" -->` marker cannot close the
    comment.
  - `main.js` placeholders are filled in one pass. A chain of `.replace`
    calls re-scanned spliced values, so a story fixture spelled
    `__TEMPLATE_JSON__` would have received the quoted template inside its
    own string literal (CWE-74). Spliced JSON also escapes `<`, `>`, `&`,
    U+2028 and U+2029.
  - `Path` coordinates and the drag-and-drop keys (`drag-key`, `drag-kind`,
    `drag-label`, `drop-key`) accept only a data path (`row.x`, `col[1]`) as
    an expression. Any other expression is refused with `InvalidPropValue`.
    Before, such expressions were copied into a quoted attribute with their
    string literals unescaped. The error message quotes the expression with
    `{:?}` and caps it at 80 characters (CWE-117).
  - The runtime decodes a `when` marker before evaluating it, so string
    comparisons such as `title == "it's"` match. They never matched before,
    because `"` was compared in its escaped form.
  - New `tests/hostile_literals.rs` covers 26 payloads (CWE-79, -80, -83,
    -116, -1336, -74, -176, -158, -838) in six shapes:
    - every prop of every dispatched tag;
    - expressions, both hand-built and parsed by the real `.mll` parser;
    - hostile `.msl` style values;
    - story fixtures.

    A small HTML tokenizer is the oracle, with an allow-list of the layout's
    own placeholders. Every oracle has a negative control, and per-tag
    vacuity checks prove the run tested something. The escaper tests cover
    every character pair.
  - Reach is pinned, not assumed:
    - Expressions: every prop is probed on every tag (both leaf and with
      children; `Path` as a circle and as a line). The 28 sinks found are
      pinned with what each does with a hostile expression: render escaped,
      refuse, or drop. A new, lost or re-fated sink fails the test.
    - Parsed expressions: each of the six rendering sinks has its own `.mll`
      line and must show its own mark in the output.
    - Styles: the 31 tags that apply a part's style are pinned. Each must
      carry every hostile value into its output, including `Path`'s SVG
      paint.
    - Six mutants of the escapers and the path refusal are killed. Two
      single-layer mutants survive as equivalent, because the brace and
      paint escaping each have a second layer.
  - Every JSON value spliced into `main.js` goes through `js_safe_json`.
  - Follow-ups found by the security review: #22323 (a slot-bound `href`
    can carry `javascript:`), #22324 (identifiers written unescaped) and
    #22325 (a standing runtime gate). Found while pinning reach: #22327
    (three sinks silently drop a non-path expression) and #22329 (a style
    value can add CSS declarations or fetch a URL).

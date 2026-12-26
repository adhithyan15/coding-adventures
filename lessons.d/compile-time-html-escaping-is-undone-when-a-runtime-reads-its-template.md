---
category: Security boundaries
---

# Compile-time HTML escaping is undone when a runtime reads its template back through innerHTML

`mosaic-emit-html` escaped every authored literal correctly. The literal
`"{{{title}}}"` became `&#123;&#123;&#123;title&#125;&#125;&#125;`, and
unit tests confirmed the escaper. The generated `main.js` then did
`const template = root.innerHTML;`. Parsing decodes character references,
and `innerHTML` serialises `{` back as `{`, so the runtime's template engine
received `{{{title}}}`, its raw-HTML placeholder, and spliced the `title`
slot in unescaped. In Chromium, a slot value of `<img src=x onerror=…>`
executed (#22266).

The same applies to attribute values: `title="&#123;&#123;x&#125;&#125;"`
reads back as `{{x}}`. Only comment content keeps entities verbatim. That is
why the `<!-- mosaic-if when="…" -->` markers looked safe and the text nodes
were not.

**The rule:** an escape is only valid between the escaper and its intended
decoder. If any other parse/serialise step sits between them (DOM
round-trip, JSON re-encoding, a second template pass), the escape is
consumed early. So hand the runtime the exact string the compiler produced:
here, the template is embedded as a JSON string in `main.js`.

**Two follow-ons found while testing the fix:**

1. *Chained `.replace()` placeholder filling re-scans spliced values.*
   Once the template became a `__TEMPLATE_JSON__` placeholder, a story
   fixture (spliced earlier through `__FALLBACK_PROPS_JSON__`) that spelled
   `__TEMPLATE_JSON__` would receive the quoted template inside its own
   string literal. That is code injection. Fill all placeholders in one
   pass that never rescans a value.
2. *"Pass the rest through unchanged" is not a safe fallback.* The helper
   that turned `col[1]` into `col.1` copied non-path expressions verbatim
   into a quoted attribute, string literals included. Refuse anything that
   is not in the accepted shape.

**How to test it:** do not unit-test the escaper alone. Emit through the
public entry point with a hostile corpus, then check what the *runtime*
consumes (the decoded JSON template), using a tokenizer-based oracle.
Give every oracle a negative control, plus a check that most emits
actually produced output. Here a missing `kind:` made every `Path` emit
fail. Without that check the run would have passed without testing `Path`,
which turned out to hold the second sink. See `code/packages/rust/mosaic-emit-html/tests/hostile_literals.rs`.

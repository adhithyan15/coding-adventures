### Fixed — choosing a fresh loop name no longer rescans the names already taken (#22375)

When a callee `For` would capture a consumer name, hygiene renames its
binding to `<name>-in<n>`, with the smallest `n` not taken. The search
started at `n = 1` on every rename and stepped past every `<name>-in<k>`
already taken. A layout with K loops binding `row-in1 … row-inK` and B
capturing loops binding `row` cost O(B × (K + B)) per mount: 148 s for one
mount at K = B = 12,000 (MEDIUM, CWE-407).

- `Hygiene` keeps, per binding name, the next `n` to try. The key is the
  name's camelCase spelling, the spelling the taken set compares. The
  camelCase of `<binder>-in<n>` depends only on the binder's camelCase
  and `n`, so every spelling of one name (`row-a`, `rowA`) steps through
  the same candidates and shares the counter.
- `taken` only grows, so every `n` a counter has passed is still taken:
  the first free `n` from the counter is the smallest free `n`, and the
  names chosen are unchanged. Choosing every fresh name for one mount
  costs O(B + K).
- Its review found a second quadratic, already on `main`. A `For` may
  repeat `as:` or `index:`, and hygiene walked the whole body once per
  capturing binder: P binders over N nodes cost O(P × N), uncharged, and
  P = N = 20,000 took 73 s for one mount. Each `For`'s capturing binders
  now get their fresh names first, and its body is walked once with the
  whole renaming (`rename_loop_variables`). That alone halved the cost
  (37.7 s): once renamed, the binders were P distinct names copied into
  every scope inside the loop. The analyzer now refuses the repeats
  (#22424), and only a loop copies a scope (see the next entry).
  - A repeated name keeps its first fresh name for its uses, as the
    one-at-a-time renames left it.
  - A nested loop that binds a name again shadows only that name, for
    its own body. The shadowed names are a stack along the walk, not a
    copy of the renaming.

Tests: `tests/hygiene_cost.rs`.
- Two timing tests compare the renames with the same layout resolved
  without a capture: 4,000 taken names and 4,000 capturing loops binding
  `row`, and the same with the 4,000 binders spelled 4,000 different
  ways. On the old code they took 12.2 s and 20.2 s against 2.2 s; they
  now take about the same as the layout without a capture.
- Three equivalence tests pin the names the old rule chose: a gap filled
  first, two spellings of one name never colliding, and each name
  counting from its own smallest free `n`. They pass on the old code.
- One `For` binding `row` 4,000 times over 4,000 nodes (5.2 s against
  0.36 s on the old code) is now refused at once with one small error.
  Two more equivalence tests pin a name bound as both `as:` and
  `index:` and a nested rebinding, with a sibling after it, to the old
  output. A differential fuzz of the
  review's generator, extended with repeated binders, matched the old
  code on 60,000 layouts, about 39,600 of them with renames.

Mutants: 13, all killed. Five are on the counter: one keyed by raw
spelling dies only to the spelling test, and one counter for all names
dies only to the per-name test. Eight are on the one-walk rename: shadowing
ignored or never restored, the last rename winning, the walk stopping
early, expressions or rebinding missed, literals renamed, and the body
never walked.

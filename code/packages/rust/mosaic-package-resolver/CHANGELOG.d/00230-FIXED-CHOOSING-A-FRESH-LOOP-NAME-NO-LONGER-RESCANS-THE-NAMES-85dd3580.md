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
  names chosen are unchanged. One mount's renames cost O(B + K).

Tests: `tests/hygiene_cost.rs`.
- Two timing tests compare the renames with the same layout resolved
  without a capture: 4,000 taken names and 4,000 capturing loops binding
  `row`, and the same with the 4,000 binders spelled 4,000 different
  ways. On the old code they took 12.2 s and 20.2 s against 2.2 s; they
  now take about the same as the layout without a capture.
- Three equivalence tests pin the names the old rule chose: a gap filled
  first, two spellings of one name never colliding, and each name
  counting from its own smallest free `n`. They pass on the old code.

Mutants: 5, all killed. A counter keyed by raw spelling dies only to the
spelling test; one counter for all names dies to the per-name test.

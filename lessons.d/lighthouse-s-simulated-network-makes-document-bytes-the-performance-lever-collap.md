---
category: Testing & coverage
---

# Lighthouse's simulated network makes document bytes the performance lever; collapsed details do not help

`/products/wayback/` scored Lighthouse performance exactly 0.95 (the gate) at 96 KB
of HTML with 75 entry cards. The obvious fixes did nothing: wrapping each era of
the gate-level zoo in a native `<details>` left the score at 0.95, because a
collapsed `<details>` is still in the document and Lighthouse's default simulated
mobile network charges for every byte of it.

What the numbers showed (single probe, desktop form factor, simulated throttling):
first contentful paint is about 0.8 s up to roughly 44 KB, 0.9 s to roughly 66 KB
and 1.1 s above that, with the score steps that follow (0.98-0.99, 0.97-0.98,
0.95-0.96); the harness reads about 0.01 lower than a bare probe. The steps sit at
TCP slow-start window boundaries, so 80 KB and 96 KB scored the same and 43 KB
jumped a whole step.

What worked: shrink the document, not the rendering. Compact cards (no wrapper
lists, no per-path `<code>`, link text that does not repeat the href), slice the
inlined stylesheet to the classes the page uses and minify it (every page got
smaller), and move the zoo's 44 cards to their own page with an index of names on
the main page. The main page went 96 KB to 43 KB and 0.95 to 0.97 in the real
harness; the zoo page is 41 KB and 0.98.

Do differently. When a long list page sits at the performance gate, measure
`first-contentful-paint` with a single probe (`lh-probe`-style, one URL, one run)
before trying CSS tricks; keep list pages under about 44 KB, or split them; and
do not expect `content-visibility` or `<details>` to change a score that is bound
by transfer size. The generated "Used across the repository" docs page (353 linked
spec files, 76 KB) is the counter-example we accepted: it is not a Lighthouse
target because linking every file costs more than the budget allows.

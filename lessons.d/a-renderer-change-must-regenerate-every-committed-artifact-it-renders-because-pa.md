---
category: CI & GitHub Actions
---

# A renderer change must regenerate every committed artifact it renders, because path-gated jobs hide the drift

#21038 changed `paint-vm-svg` so that every SVG it renders carries a
`viewBox` and `preserveAspectRatio="xMidYMid meet"`. That was a real fix: CSS
can now scale a figure instead of cropping it. It did not regenerate the one
committed book figure drawn by that renderer,
`spanish/book/figures/ES-C06-cafe-etymology.svg`, or its hash in
`core/generated-figure-hashes.d/spanish.json`.

Main stayed green for two days anyway. `check:figures` runs only in the
"Build all human-language books" job, and that job runs only when a diff
touches the human-languages paths or the books workflow. #21038 touched
neither. Every later PR skipped the job too, so the drift sat unseen until an
unrelated PR (#21106, which edited `human-languages-books.yml`) ran it and went
red on a file it never touched.

What to do differently: when you change a renderer, serializer or code
generator, find every committed artifact it produces before you push. Search
for consumers of the changed package and their `--check`/`--write` scripts,
not just its own tests. Then run the generator's write mode and commit the
result in the same PR. If those consumers sit behind a path-gated job, that
job's green check on your PR means "skipped", not "passed".

When an unrelated PR goes red on a generated file it never touched, reproduce
the check on `main` first. A clean reproduction there means the bug is on
main, and the fix belongs in its own small PR.

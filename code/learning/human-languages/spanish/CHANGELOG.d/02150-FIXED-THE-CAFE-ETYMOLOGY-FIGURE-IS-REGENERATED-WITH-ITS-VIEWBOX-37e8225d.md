## Fixed — the café etymology figure is regenerated with its viewBox

- **`ES-C06-cafe-etymology.svg` is regenerated, and its hash in `core/generated-figure-hashes.d/spanish.json` is updated.** Since #21038, `paint-vm-svg` writes a `viewBox` and `preserveAspectRatio="xMidYMid meet"` on every SVG it renders, so CSS can scale the figure instead of cropping it. The committed figure predated that change. `check:figures` therefore failed for any PR whose diff triggered the "Build all human-language books" job. Most PRs skip that job, which is how main stayed green. The only change to the figure is the two new attributes on the root `<svg>` element.


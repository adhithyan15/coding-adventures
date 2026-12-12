### Raise the /factory/ page's Lighthouse performance from 0.95 to 0.97

- **Measured cause:** `/factory/` was 75 KB, and the Lighthouse gate scores by document bytes. The "Now building" feed (22 KB) and the "Recently learned" list (12 KB) were most of the excess. The score was exactly the 0.95 gate, so the next generated item could have failed it.
- **Fix, with nothing removed:** `/factory/` now shows three changes per product line, eight in-progress rows and five lessons, and links to the full feed at the new `/factory/now-building/` (up to eight per line, every in-progress row, the open-PR snapshot) and to `/factory/lessons/`. Chart markers share one `<g>` and chart coordinates drop a trailing `.0`.
- **Result:** `/factory/` is 53 KB and scores 0.97 on all five Lighthouse samples; accessibility stays 1.00. The new page is a constant in `now-building-page.ts`, not a `data/pages/*.page` file, so the build-tool source-input registry (mirrored into every language) is unchanged.
- **Gate:** the `factory` target now requires 0.97, with a 72 KB ceiling, and `factory-now-building` is a new target.

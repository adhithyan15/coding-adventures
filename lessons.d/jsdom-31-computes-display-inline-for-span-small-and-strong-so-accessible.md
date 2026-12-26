---
category: TypeScript / JavaScript
---

# jsdom 31 computes display inline for span, small and strong, so accessible names lose the spaces between them

**What went wrong.** Moving `ml-learning-visualizer` from jsdom 25 to 31 failed
two `getByRole("button", { name })` tests. A button holding
`<span>XNOR Gate</span><small>Logic</small>` was named "XNOR GateLogic": Testing
Library adds a space between children only when `getComputedStyle` does not say
`inline`, and jsdom 31 now says `inline` for these elements. Tests load no CSS,
so the grid layout that separates them on screen is not seen.

**Fix.** Put a literal `{" "}` between the elements in the component. A grid or
flex layout ignores it, and the name no longer depends on CSS.

**Do differently.** Do not rely on the layout to separate the words of an
accessible name. Do not loosen the query to hide the missing space.

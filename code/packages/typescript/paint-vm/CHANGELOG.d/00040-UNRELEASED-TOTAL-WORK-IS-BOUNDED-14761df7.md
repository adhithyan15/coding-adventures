## Unreleased — total work is bounded

### Fixed

Found in the REPO01 1b security reviews (rounds 1 and 2):

- **Depth was bounded but total work was not.** A scene built in code can
  share a child (`[g, g]`, with `g`'s children `[h, h]`, ...), so 60 levels
  deep it draws 2^60 leaves.
  - Each render now has a budget of `RENDER_BUDGET` (2^20) units. Every
    dispatch costs one unit.
  - The new `vm.charge(units)` lets a handler add the cost of its
    instruction's own size. Otherwise a path of 1000 shared commands under 19
    shared groups is cheap to dispatch but huge to write.
  - A render is one `execute()`, or one `dispatch()` from outside any render.
  - A nested `execute()` shares its enclosing budget, including when the
    render began with `dispatch()`.
  - Past the budget, the new `SceneTooLargeError` is thrown.
- **`deepEqual()` has a comparison budget** of 2^22 units.
  - Every pair costs a unit, equal or not, plus an array's length, an
    object's key count, or one unit per 1024 characters of a string.
  - `patch()` shares one budget across all its comparisons, not one per
    instruction.
- **Typed arrays now compare by identity, as the documentation always said.**
  Previously two equal 2048 x 2048 images took 11 s and 1.3 GB to compare,
  byte by byte.
- **`PaintHandler`'s documentation now says handlers must be synchronous**,
  and must draw children through `vm.dispatch`.

### Verified

- **Limits:**
  - 60 levels of shared children are refused after exactly `RENDER_BUDGET`
    dispatches.
  - `RENDER_BUDGET` one-unit instructions draw, and one more is refused.
  - A handler charging 1000 units per leaf is refused proportionally sooner.
  - Charges that are not a finite positive number charge nothing.
- **Renders:**
  - A refusal does not poison the next render.
  - Top-level `dispatch()` calls get separate budgets.
  - A nested `execute()` shares its budget, whether the render began with
    `execute()` or with `dispatch()`.
- **Comparisons:**
  - `deepEqual` refuses 40-level shared graphs, and 19-level graphs carrying
    10,000-element equal arrays.
  - `patch()` refuses 64 comparisons that each fit alone.
  - Typed arrays compare by identity.
- **Negative controls** each fail their test:
  - making nested renders start a fresh budget;
  - ignoring depth when deciding the outermost render;
  - giving `patch()` a budget per comparison.
- 64 tests; 100% lines, 99.15% branches. All 1,181 book figures are
  byte-identical.


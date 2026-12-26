## Unreleased — total work is bounded

### Fixed

- Depth was bounded but total work was not. Found in the REPO01 1b security
  review: a scene built in code can share a child (`[g, g]`, with `g`'s
  children `[h, h]`, ...), so 60 levels deep it draws 2^60 leaves, and
  `deepEqual()` on two such graphs compares as many. Each render may now
  dispatch at most `MAX_DISPATCHES` (2^20) instructions, and each
  `deepEqual()` may compare at most 2^22 values. Past that they throw the new
  `SceneTooLargeError`. A render is one `execute()`, or one `dispatch()` from
  outside any render; a nested `execute()` shares its enclosing budget.

### Verified

- 60 levels of shared children are refused after exactly `MAX_DISPATCHES`
  dispatches, in well under a second.
- Exactly `MAX_DISPATCHES` instructions draw, and one more is refused.
- A refusal does not poison the next render. Top-level `dispatch()` calls get
  separate budgets; a nested `execute()` does not. Negative control: making
  nested renders start a fresh budget fails that test.
- `deepEqual` refuses two 40-level shared graphs. A graph against itself is
  still one identity check.
- 59 tests; 100% lines, 99.03% branches. All 1,181 book figures are
  byte-identical.


### Changed

- **Breaking:** components and hooks take what they need from the browser as
  parameters (`src/ports.ts`): `Table`, `DataTable` and `CanvasTable` take
  `host`; `useReducedMotion` takes `matchMedia`; `useAnimatedNumber`,
  `useAnimationFrame` and `useAutoStep` take a frame scheduler first;
  `useColumnResize` takes `dragTarget`; `CalendarView` takes `now`.
- Tests run under `test-bootstrap --dom` on `dom-env`; Vitest and jsdom are
  gone.

### Fixed

- A canvas, scheduler, media query or clock that fails no longer takes the
  component down; a nonsense pixel ratio or frame delta is bounded.

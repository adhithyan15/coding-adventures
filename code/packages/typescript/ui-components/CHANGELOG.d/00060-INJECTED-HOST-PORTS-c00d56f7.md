## Unreleased

### Changed

- **Breaking:** components and hooks take what they need from the browser as
  parameters (`src/ports.ts`): `Table`, `DataTable` and `CanvasTable` take
  `host`; `useReducedMotion` takes `matchMedia`; `useAnimatedNumber`,
  `useAnimationFrame` and `useAutoStep` take a frame scheduler first;
  `useColumnResize` takes `dragTarget`; `CalendarView` takes `now`.
- **Behaviour:** one animation frame is taken to be at most 1 second
  (`MAX_FRAME_DELTA_MS`) and never negative, so a tab left hidden no longer
  asks `useAutoStep` for every step it missed.
- **Behaviour:** a canvas is scaled by at most 4 device pixels per CSS pixel
  (`MAX_PIXEL_RATIO`); a ratio that is not a positive number counts as 1.
- **Behaviour:** `useAnimatedNumber` shows the target if the clock answers
  `NaN`, and stays between the two values if the clock jumps.
- Tests run under `test-bootstrap --dom` on `dom-env`; Vitest and jsdom are
  gone. What a port throws propagates, and a test shows it for each port.

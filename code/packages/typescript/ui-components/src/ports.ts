/**
 * # What these components ask of their host
 *
 * A component that draws, animates or reads a preference needs something from
 * the browser. It does not reach for it: the application passes it in, so that
 * a test can pass a fake, including one that fails (BR05 §10, CLAUDE.md rules
 * 16 and 17). This library has no default for any of them: a production
 * implementation exists only at the application's boundary. Each interface
 * holds only what its consumer uses, and each entry below gives the browser
 * line an application writes. Make them once, outside any component.
 *
 * | Port | Taken by | In a browser |
 * |---|---|---|
 * | `dragTarget` | tables, `useColumnResize` | `document` |
 * | `canvas` | canvas tables | `getContext("2d")`, `devicePixelRatio` |
 * | `frames` | the animation hooks | `performance.now`, `requestAnimationFrame` |
 * | `matchMedia` | `useReducedMotion` | `window.matchMedia` |
 * | `now` | `CalendarView` | `() => new Date()` |
 *
 * The clock of `CalendarView` is a plain `() => Date`, declared on its props.
 *
 * What a port throws is never caught here, but where it ends up depends on
 * where it was called. A throw during render or an effect reaches React and its
 * error boundaries. A throw inside a frame callback or an event listener does
 * not: it goes to the host's global error handler.
 *
 * Not yet ports: `getComputedStyle` (the two tables and `useCanvasTheme`) and
 * `ResizeObserver` (`CanvasTable`) are still read from the browser.
 */

/**
 * Where a column drag listens for the pointer once it has left the handle.
 *
 * Browser, at the app boundary: `const dragTarget = document;`
 */
export interface DragTarget {
  addEventListener(type: "mousemove" | "mouseup", listener: (event: MouseEvent) => void): void;
  removeEventListener(type: "mousemove" | "mouseup", listener: (event: MouseEvent) => void): void;
}

/**
 * A 2D drawing surface over a canvas element.
 *
 * Browser, at the app boundary:
 * `{ context: (c) => c.getContext("2d"), pixelRatio: () => window.devicePixelRatio }`
 */
export interface CanvasSurface {
  /** `null` where there is nothing to draw with. */
  context(canvas: HTMLCanvasElement): CanvasRenderingContext2D | null;
  /** Device pixels per CSS pixel. */
  pixelRatio(): number;
}

/**
 * What an HTML table needs.
 *
 * Browser, at the app boundary: `const host = { dragTarget: document };`
 */
export interface TableHost {
  readonly dragTarget: DragTarget;
}

/**
 * What a canvas table needs.
 *
 * Browser, at the app boundary: `const host = { dragTarget: document, canvas };`
 */
export interface CanvasHost extends TableHost {
  readonly canvas: CanvasSurface;
}

/**
 * Animation frames and the clock they are timed by, in milliseconds.
 *
 * Browser, at the app boundary:
 * `{ now: () => performance.now(), request: (cb) => requestAnimationFrame(cb),
 *    cancel: (id) => cancelAnimationFrame(id) }`
 */
export interface FrameScheduler {
  now(): number;
  request(callback: (time: number) => void): number;
  cancel(handle: number): void;
}

export interface MediaQueryState {
  readonly matches: boolean;
  addEventListener(type: "change", listener: (event: { matches: boolean }) => void): void;
  removeEventListener(type: "change", listener: (event: { matches: boolean }) => void): void;
}

/**
 * The host's media queries.
 *
 * Browser, at the app boundary: `const matchMedia = (q) => window.matchMedia(q);`
 */
export type MatchMedia = (query: string) => MediaQueryState;

/** The largest ratio a canvas is scaled by: its area grows with the square. */
export const MAX_PIXEL_RATIO = 4;

/**
 * A ratio that is safe to size a canvas with. A host that answers 0, a
 * negative number, `NaN` or infinity gets 1; a huge one gets
 * {@link MAX_PIXEL_RATIO} (CWE-20, CWE-1284).
 */
export function safePixelRatio(ratio: number): number {
  return Number.isFinite(ratio) && ratio > 0 ? Math.min(ratio, MAX_PIXEL_RATIO) : 1;
}

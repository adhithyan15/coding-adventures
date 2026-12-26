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
 * | `computedStyle` | tables, `useCanvasTheme` | `window.getComputedStyle` |
 * | `observeResize` | canvas tables | `ResizeObserver` |
 * | `canvas` | canvas tables | `getContext("2d")`, `devicePixelRatio` |
 * | `frames` | canvas tables, the animation hooks | `performance.now`, `requestAnimationFrame` |
 * | `matchMedia` | `useReducedMotion` | `window.matchMedia` |
 * | `now` | `CalendarView` | `() => new Date()` |
 *
 * The clock of `CalendarView` is a plain `() => Date`, declared on its props.
 *
 * What a port throws is never caught here, but where it ends up depends on
 * where it was called. A throw during render or an effect reaches React and its
 * error boundaries. A throw inside a frame callback or an event listener does
 * not: it goes to the host's global error handler.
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
 * Every computed property the components read, and no other: the writing
 * direction, and the theme's custom properties from `theme.css`.
 */
export type StyleProperty =
  | "direction"
  | "--panel-bg"
  | "--body-text"
  | "--panel-header"
  | "--tab-active-text"
  | "--panel-border"
  | "--sans";

/** The computed values of one element. `""` where a property is unset. */
export interface ComputedStyleValues {
  getPropertyValue(property: StyleProperty): string;
}

/**
 * Reads an element's computed style.
 *
 * Browser, at the app boundary:
 * `const computedStyle = (element) => window.getComputedStyle(element);`
 */
export type ComputedStyle = (element: Element) => ComputedStyleValues;

/**
 * Tells `onWidth` the element's content width, in CSS pixels, whenever it
 * changes, until the returned function is called. That function may be called
 * more than once.
 *
 * A host may report as often as it likes: `CanvasTable` keeps the last width
 * and redraws at most once per animation frame, so a storm of reports costs
 * one redraw a frame (CWE-400).
 *
 * Browser, at the app boundary:
 *
 * ```ts
 * const observeResize = (element, onWidth) => {
 *   const observer = new ResizeObserver((entries) => {
 *     for (const entry of entries) onWidth(entry.contentRect.width);
 *   });
 *   observer.observe(element);
 *   return () => observer.disconnect();
 * };
 * ```
 */
export type ObserveResize = (element: Element, onWidth: (width: number) => void) => () => void;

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
 * Browser, at the app boundary:
 * `const host = { dragTarget: document, computedStyle };`
 */
export interface TableHost {
  readonly dragTarget: DragTarget;
  readonly computedStyle: ComputedStyle;
}

/**
 * What a canvas table needs.
 *
 * Browser, at the app boundary:
 * `const host = { dragTarget: document, computedStyle, canvas, observeResize, frames };`
 */
export interface CanvasHost extends TableHost {
  readonly canvas: CanvasSurface;
  readonly observeResize: ObserveResize;
  /** Paces the redraws that follow a resize. */
  readonly frames: FrameScheduler;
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

/** The longest style value that is taken up; a font list is far shorter. */
export const MAX_STYLE_VALUE_LENGTH = 1024;

/**
 * A computed value, trimmed, or `fallback` where it is empty, not a string, or
 * longer than {@link MAX_STYLE_VALUE_LENGTH} (CWE-20, CWE-1284). What the
 * text says is not judged: a canvas ignores a colour it cannot read.
 */
export function safeStyleValue(value: unknown, fallback: string): string {
  if (typeof value !== "string" || value.length > MAX_STYLE_VALUE_LENGTH) return fallback;
  return value.trim() || fallback;
}

/** The widest a canvas is made to follow its container, in CSS pixels. */
export const MAX_CANVAS_WIDTH = 16_384;

/**
 * A reported width that is safe to lay out with: `previous` for a negative,
 * `NaN` or infinite one, and at most {@link MAX_CANVAS_WIDTH}.
 */
export function safeCanvasWidth(width: number, previous: number): number {
  return Number.isFinite(width) && width >= 0 ? Math.min(width, MAX_CANVAS_WIDTH) : previous;
}

/** The width a container starts at: 800 where it has none, and capped. */
export function initialCanvasWidth(container: { readonly clientWidth: number }): number {
  return safeCanvasWidth(container.clientWidth || 800, 800);
}

/**
 * The longest side of a backing store a browser reliably gives a canvas, in
 * device pixels: past that it leaves the canvas blank.
 */
export const MAX_BACKING_SIDE = 32_767;

/**
 * `ratio`, lowered as far as it must be for neither side times it to pass
 * {@link MAX_BACKING_SIDE}.
 */
export function backingRatio(ratio: number, logicalWidth: number, logicalHeight: number): number {
  const longest = Math.max(logicalWidth, logicalHeight);
  return longest * ratio > MAX_BACKING_SIDE ? MAX_BACKING_SIDE / longest : ratio;
}

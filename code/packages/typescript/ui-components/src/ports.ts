/**
 * # What these components ask of their host
 *
 * A component that draws, animates or reads a preference needs something from
 * the browser. It does not reach for it: the application passes it in, so that
 * a test can pass a fake, including one that fails (BR05 §10, CLAUDE.md rules
 * 16 and 17). There are no defaults here. Each interface holds only what its
 * consumer uses, and each browser implementation is a line or two:
 *
 * ```ts
 * const canvas = { context: (c) => c.getContext("2d"), pixelRatio: () => window.devicePixelRatio };
 * const frames = {
 *   now: () => performance.now(),
 *   request: (cb) => requestAnimationFrame(cb),
 *   cancel: (id) => cancelAnimationFrame(id),
 * };
 * const matchMedia = (query) => window.matchMedia(query);
 * const dragTarget = document;
 * ```
 *
 * Make them once, outside any component.
 */

/** Where a column drag listens for the pointer once it has left the handle. */
export interface DragTarget {
  addEventListener(type: "mousemove" | "mouseup", listener: (event: MouseEvent) => void): void;
  removeEventListener(type: "mousemove" | "mouseup", listener: (event: MouseEvent) => void): void;
}

/** A 2D drawing surface over a canvas element. */
export interface CanvasSurface {
  /** `null` where there is nothing to draw with. */
  context(canvas: HTMLCanvasElement): CanvasRenderingContext2D | null;
  /** Device pixels per CSS pixel. */
  pixelRatio(): number;
}

/** What an HTML table needs. */
export interface TableHost {
  readonly dragTarget: DragTarget;
}

/** What a canvas table needs. */
export interface CanvasHost extends TableHost {
  readonly canvas: CanvasSurface;
}

/** Animation frames and the clock they are timed by, in milliseconds. */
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

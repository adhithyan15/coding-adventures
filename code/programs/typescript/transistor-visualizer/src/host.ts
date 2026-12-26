/**
 * The browser's side of the host ports `ui-components` takes. Only production
 * wiring lives here; a test of this app passes its own fakes.
 */
export const frames = {
  now: (): number => performance.now(),
  request: (callback: (time: number) => void): number => requestAnimationFrame(callback),
  cancel: (handle: number): void => cancelAnimationFrame(handle),
};

export const matchMedia = (query: string): MediaQueryList => window.matchMedia(query);

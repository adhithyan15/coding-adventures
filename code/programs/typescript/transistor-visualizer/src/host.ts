/**
 * The browser's side of the host ports `ui-components` takes. The app's modules
 * import these directly; they are not injected, so a test cannot replace them
 * until the app is migrated.
 */
export const frames = {
  now: (): number => performance.now(),
  request: (callback: (time: number) => void): number => requestAnimationFrame(callback),
  cancel: (handle: number): void => cancelAnimationFrame(handle),
};

export const matchMedia = (query: string): MediaQueryList => window.matchMedia(query);

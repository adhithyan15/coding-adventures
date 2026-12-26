/**
 * Fakes of the host ports (`../ports.ts`): well-behaved ones that record what
 * they were asked, and faulting ones. They implement the interfaces; none
 * wraps or spies on a real object (BR05 §10).
 */
import type {
  CanvasHost,
  ComputedStyle,
  DragTarget,
  FrameScheduler,
  MatchMedia,
  ObserveResize,
  TableHost,
} from "../ports.js";

/** Computed style from a table of values; anything else reads as unset. */
export function fakeStyle(values: Record<string, unknown> = {}): ComputedStyle {
  return () => ({ getPropertyValue: (property) => (values[property] ?? "") as string });
}

/** Resize reports the test sends itself, and a count of what was stopped. */
export function fakeResize(): ObserveResize & { report(width: number): void; listening(): number; stopped(): number } {
  const heard = new Set<(width: number) => void>();
  let stops = 0;
  const observe: ObserveResize = (_element, onWidth) => {
    heard.add(onWidth);
    return () => {
      stops++;
      heard.delete(onWidth);
    };
  };
  return Object.assign(observe, {
    report: (width: number) => {
      for (const onWidth of [...heard]) onWidth(width);
    },
    listening: () => heard.size,
    stopped: () => stops,
  });
}

/** What an HTML table needs, all fake. */
export function fakeTableHost(values: Record<string, unknown> = {}): TableHost {
  return { dragTarget: fakeDragTarget(), computedStyle: fakeStyle(values) };
}

type Listener = (event: MouseEvent) => void;

/** A drag target that keeps its own listeners. */
export function fakeDragTarget(): DragTarget & { count(): number; fire(type: string, clientX?: number): void } {
  const heard = new Map<string, Set<Listener>>();
  const of = (type: string): Set<Listener> => heard.get(type) ?? heard.set(type, new Set()).get(type)!;
  return {
    addEventListener: (type, listener) => void of(type).add(listener),
    removeEventListener: (type, listener) => void of(type).delete(listener),
    count: () => [...heard.values()].reduce((sum, set) => sum + set.size, 0),
    fire: (type, clientX = 0) => {
      for (const listener of [...of(type)]) listener({ clientX } as MouseEvent);
    },
  };
}

/** Every drawing call and property write, in order. */
export interface Drawing {
  readonly calls: [string, unknown[]][];
}

/**
 * A canvas that records. `failOn` names a method that throws when called, as a
 * lost surface does.
 */
export function fakeCanvas(
  options: { ratio?: number; failOn?: string; style?: Record<string, unknown> } = {},
): CanvasHost &
  Drawing & { readonly observeResize: ReturnType<typeof fakeResize>; readonly frames: ReturnType<typeof fakeFrames> } {
  const calls: [string, unknown[]][] = [];
  const context = new Proxy<Record<string, unknown>>(
    {},
    {
      get: (kept, name: string) =>
        name in kept
          ? kept[name]
          : (...args: unknown[]) => {
              if (name === options.failOn) throw new Error("surface lost");
              calls.push([name, args]);
              return name === "measureText" ? { width: 10 } : undefined;
            },
    },
  );
  return {
    calls,
    ...fakeTableHost(options.style),
    observeResize: fakeResize(),
    frames: fakeFrames(),
    canvas: {
      context: () => context as unknown as CanvasRenderingContext2D,
      pixelRatio: () => options.ratio ?? 1,
    },
  };
}

/** Frames and a clock that move only when the test says so. */
export function fakeFrames(): FrameScheduler & { time: number; pending(): number; step(by: number): void } {
  const waiting = new Map<number, (time: number) => void>();
  let next = 0;
  const frames = {
    time: 0,
    now: () => frames.time,
    request: (callback: (time: number) => void) => (waiting.set(++next, callback), next),
    cancel: (handle: number) => void waiting.delete(handle),
    pending: () => waiting.size,
    /** Move the clock and run what was waiting. */
    step: (by: number) => {
      frames.time += by;
      const due = [...waiting.values()];
      waiting.clear();
      for (const callback of due) callback(frames.time);
    },
  };
  return frames;
}

/** One media query whose answer the test can change. */
export function fakeMatchMedia(matches: boolean): MatchMedia & { set(to: boolean): void; listeners(): number } {
  const heard = new Set<(event: { matches: boolean }) => void>();
  let now = matches;
  const match: MatchMedia = () => ({
    matches: now,
    addEventListener: (_type, listener) => void heard.add(listener),
    removeEventListener: (_type, listener) => void heard.delete(listener),
  });
  return Object.assign(match, {
    set: (to: boolean) => {
      now = to;
      for (const listener of [...heard]) listener({ matches: to });
    },
    listeners: () => heard.size,
  });
}

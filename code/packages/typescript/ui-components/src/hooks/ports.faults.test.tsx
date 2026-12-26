/**
 * Fault and CWE emulation tests for the ports the hooks take (BR05 §8.1,
 * §10.2). Each fake implements the port and misbehaves; the test states what
 * the caller sees and that nothing is left running.
 */
import { describe, it, expect, afterEach } from "@coding-adventures/test-bootstrap";
import { renderHook, act, cleanup } from "@testing-library/react";
import { useAnimatedNumber } from "./useAnimatedNumber.js";
import { MAX_FRAME_DELTA_MS, useAnimationFrame, useAutoStep } from "./useAnimationFrame.js";
import { useColumnResize } from "./useColumnResize.js";
import { useReducedMotion } from "./useReducedMotion.js";
import { fakeDragTarget, fakeFrames } from "../testing/fakes.js";
import { MAX_PIXEL_RATIO, safePixelRatio } from "../ports.js";
import type { FrameScheduler, MatchMedia } from "../ports.js";

afterEach(cleanup);

const lost = (): never => {
  throw new Error("unavailable");
};

function animate(frames: FrameScheduler) {
  return renderHook(({ target }) => useAnimatedNumber(frames, target, 100), { initialProps: { target: 1 } });
}

describe("CWE-20, CWE-1284: pixel ratio", () => {
  it("is 1 for what is not a positive number, and bounded", () => {
    expect([0, -2, Number.NaN, Infinity, 2, 1e9].map(safePixelRatio)).toEqual([1, 1, 1, 1, 2, MAX_PIXEL_RATIO]);
  });
});

describe("frames: useAnimatedNumber", () => {
  it("CWE-682: a clock that jumps back holds the start, one that leaps ends", () => {
    const frames = fakeFrames();
    const { result, rerender } = animate(frames);
    rerender({ target: 3 });
    act(() => frames.step(-5000));
    expect(result.current).toBe(1);
    act(() => frames.step(1e9));
    expect(result.current).toBe(3);
    expect(frames.pending()).toBe(0);
  });

  it("CWE-20: a clock that answers NaN arrives", () => {
    const frames = fakeFrames();
    const { result, rerender } = animate(frames);
    rerender({ target: 3 });
    act(() => frames.step(Number.NaN));
    expect([result.current, frames.pending()]).toEqual([3, 0]);
  });

  it("CWE-404: a frame never run leaves the last value and is withdrawn", () => {
    const frames = fakeFrames();
    const { result, rerender, unmount } = animate(frames);
    rerender({ target: 3 });
    expect(result.current).toBe(1);
    unmount();
    expect(frames.pending()).toBe(0);
  });

  it("CWE-755: a scheduler that throws shows the target at once", () => {
    const { result, rerender } = animate({ now: lost, request: lost, cancel: lost });
    rerender({ target: 3 });
    expect(result.current).toBe(3);
  });

  it("CWE-755: a clock that throws still arrives", () => {
    const frames = fakeFrames();
    const { result, rerender } = animate({ now: lost, request: frames.request, cancel: lost });
    rerender({ target: 3 });
    act(() => frames.step(1));
    expect(result.current).toBe(3);
  });
});

describe("frames: useAnimationFrame", () => {
  it("CWE-400, CWE-835: one frame is at most a second, and never negative", () => {
    const frames = fakeFrames();
    const deltas: number[] = [];
    renderHook(() => useAnimationFrame(frames, (delta) => deltas.push(delta), true));
    for (const by of [16, 1e12, -5e11]) act(() => frames.step(by));
    act(() => frames.step(16));
    expect(deltas).toEqual([0, MAX_FRAME_DELTA_MS, 0, 16]);
  });

  it("CWE-400: a leap asks useAutoStep for one second of steps", () => {
    const frames = fakeFrames();
    let steps = 0;
    renderHook(() => useAutoStep(frames, () => steps++, 100, true));
    act(() => frames.step(16));
    act(() => frames.step(1e12));
    expect(steps).toBe(100);
  });

  it("CWE-672: a frame run after unmount, past a cancel that throws, does nothing", () => {
    const frames = fakeFrames();
    let calls = 0;
    const { unmount } = renderHook(() =>
      useAnimationFrame({ now: frames.now, request: frames.request, cancel: lost }, () => calls++, true));
    unmount();
    act(() => frames.step(16));
    expect([calls, frames.pending()]).toEqual([0, 0]);
  });

  it("CWE-755: a scheduler that gives no frame stops the loop", () => {
    let calls = 0;
    const { unmount } = renderHook(() =>
      useAnimationFrame({ now: lost, request: lost, cancel: () => {} }, () => calls++, true));
    unmount();
    expect(calls).toBe(0);
  });
});

describe("matchMedia: useReducedMotion", () => {
  it("CWE-755: where it throws, motion is not reduced", () => {
    const { result, unmount } = renderHook(() => useReducedMotion(lost));
    expect(result.current).toBe(false);
    unmount();
  });

  it("CWE-755: a listener that cannot be added leaves the first answer", () => {
    const match: MatchMedia = () => ({ matches: true, addEventListener: lost, removeEventListener: lost });
    const { result, unmount } = renderHook(() => useReducedMotion(match));
    expect(result.current).toBe(true);
    unmount();
  });

  it("CWE-20: only true counts as true", () => {
    const match = (() => ({
      matches: "no",
      addEventListener: () => {},
      removeEventListener: () => {},
    })) as unknown as MatchMedia;
    const { result } = renderHook(() => useReducedMotion(match));
    expect(result.current).toBe(false);
  });
});

describe("dragTarget: useColumnResize", () => {
  it("CWE-755: a target that refuses listeners ends the drag and keeps none", () => {
    const kept = fakeDragTarget();
    let added = 0;
    const target = {
      addEventListener: (type: "mousemove" | "mouseup", listener: (event: MouseEvent) => void) => {
        if (++added === 2) lost();
        kept.addEventListener(type, listener);
      },
      removeEventListener: kept.removeEventListener,
    };
    const { result } = renderHook(() => useColumnResize({ dragTarget: target }));
    act(() => result.current.startResize("a", 0, 100));
    expect([result.current.isResizing, kept.count()]).toEqual([false, 0]);
  });

  it("CWE-755: a target that cannot remove does not break unmount", () => {
    const target = { addEventListener: () => {}, removeEventListener: lost };
    const { result, unmount } = renderHook(() => useColumnResize({ dragTarget: target }));
    act(() => result.current.startResize("a", 0, 100));
    unmount();
  });

  it("CWE-400: a drag follows the target it was given, to the minimum", () => {
    const target = fakeDragTarget();
    const { result } = renderHook(() => useColumnResize({ dragTarget: target }));
    act(() => result.current.startResize("a", 0, 100));
    act(() => target.fire("mousemove", -1e9));
    expect(result.current.getColumnWidth("a", 0)).toBe(40);
    act(() => target.fire("mouseup"));
    expect([result.current.isResizing, target.count()]).toEqual([false, 0]);
  });
});

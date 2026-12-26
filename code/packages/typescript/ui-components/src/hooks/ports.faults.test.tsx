/**
 * Fault and CWE emulation tests for the ports the hooks take (BR05 §8.1,
 * §10.2). Each fake implements the port and misbehaves; the test states what
 * the caller sees: what a port throws reaches the caller, never swallowed.
 */
import { describe, it, expect, afterEach } from "@coding-adventures/test-bootstrap";
import { renderHook, act, cleanup } from "@testing-library/react";
import { useAnimatedNumber } from "./useAnimatedNumber.js";
import { MAX_FRAME_DELTA_MS, MAX_STEPS_PER_SECOND, useAnimationFrame, useAutoStep } from "./useAnimationFrame.js";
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

  it("CWE-755: a request that throws reaches the caller", () => {
    expect(() => animate({ ...fakeFrames(), request: lost })).toThrow("unavailable");
  });

  it("CWE-755: a clock that throws reaches the caller", () => {
    expect(() => animate({ ...fakeFrames(), now: lost })).toThrow("unavailable");
  });

  it("CWE-755: a cancel that throws reaches the caller", () => {
    const { unmount } = animate({ ...fakeFrames(), cancel: lost });
    expect(() => unmount()).toThrow("unavailable");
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

  it("CWE-20, CWE-1284: a rate that is not a positive number runs nothing, a huge one is capped", () => {
    const frames = fakeFrames();
    let steps = 0;
    const { rerender } = renderHook(({ rate }) => useAutoStep(frames, () => steps++, rate, true), {
      initialProps: { rate: 0 },
    });
    act(() => frames.step(16));
    for (const [rate, expected] of [
      [Infinity, 0],
      [Number.NaN, 0],
      [-100, 0],
      [1e12, MAX_STEPS_PER_SECOND],
      [100, 100],
    ] as const) {
      rerender({ rate });
      steps = 0;
      act(() => frames.step(1000));
      expect(steps).toBe(expected);
    }
  });

  it("CWE-672, CWE-755: a cancel that throws is seen, and a late frame does nothing", () => {
    const frames = fakeFrames();
    let calls = 0;
    const { unmount } = renderHook(() =>
      useAnimationFrame({ now: frames.now, request: frames.request, cancel: lost }, () => calls++, true));
    expect(() => unmount()).toThrow("unavailable");
    act(() => frames.step(16));
    expect([calls, frames.pending()]).toEqual([0, 0]);
  });

  it("CWE-755: a request that throws at the start reaches the caller", () => {
    expect(() => renderHook(() => useAnimationFrame({ ...fakeFrames(), request: lost }, () => {}, true))).toThrow(
      "unavailable",
    );
  });

  it("CWE-755, CWE-835: a request that throws part way is seen, and ends the loop", () => {
    const frames = fakeFrames();
    let requests = 0;
    let calls = 0;
    const request = (callback: (time: number) => void): number => (++requests === 2 ? lost() : frames.request(callback));
    renderHook(() => useAnimationFrame({ ...frames, request }, () => calls++, true));
    expect(() => act(() => frames.step(16))).toThrow("unavailable");
    expect([calls, frames.pending()]).toEqual([1, 0]);
  });
});

describe("matchMedia: useReducedMotion", () => {
  it("CWE-755: what it throws reaches the caller", () => {
    expect(() => renderHook(() => useReducedMotion(lost))).toThrow("unavailable");
  });

  it("CWE-755: a listener that cannot be added reaches the caller", () => {
    const match: MatchMedia = () => ({ matches: true, addEventListener: lost, removeEventListener: () => {} });
    expect(() => renderHook(() => useReducedMotion(match))).toThrow("unavailable");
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
  it("CWE-755: a target that refuses listeners reaches the caller", () => {
    const target = { ...fakeDragTarget(), addEventListener: lost };
    const { result } = renderHook(() => useColumnResize({ dragTarget: target }));
    expect(() => act(() => result.current.startResize("a", 0, 100))).toThrow("unavailable");
  });

  it("CWE-755: a target that cannot remove reaches the caller", () => {
    const target = { ...fakeDragTarget(), removeEventListener: lost };
    const { result, unmount } = renderHook(() => useColumnResize({ dragTarget: target }));
    act(() => result.current.startResize("a", 0, 100));
    expect(() => unmount()).toThrow("unavailable");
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

import { afterEach, describe, expect, it } from "@coding-adventures/test-bootstrap";
import { renderHook, act, cleanup } from "@testing-library/react";
import { useAnimatedNumber } from "./useAnimatedNumber.js";
import { fakeFrames } from "../testing/fakes.js";

afterEach(cleanup);

describe("useAnimatedNumber", () => {
  it("starts at the target value initially", () => {
    const frames = fakeFrames();
    const { result } = renderHook(() => useAnimatedNumber(frames, 5));
    expect(result.current).toBe(5);
  });

  it("animates toward the next value", () => {
    const frames = fakeFrames();

    let target = 1;
    const { result, rerender } = renderHook(() => useAnimatedNumber(frames, target, 100));

    target = 3;
    rerender();

    act(() => {
      frames.step(50);
    });

    expect(result.current).toBeGreaterThan(1);
    expect(result.current).toBeLessThan(3);

    act(() => {
      frames.step(100);
    });

    expect(result.current).toBeCloseTo(3, 5);
    expect(frames.pending()).toBe(0);
  });
});

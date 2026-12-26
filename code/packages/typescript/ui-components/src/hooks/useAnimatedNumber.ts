import { useEffect, useRef, useState } from "react";
import type { FrameScheduler } from "../ports.js";

function easeInOutCubic(t: number): number {
  return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
}

export function useAnimatedNumber(
  frames: FrameScheduler,
  target: number,
  durationMs: number = 280,
): number {
  const [animatedValue, setAnimatedValue] = useState(target);
  const valueRef = useRef(target);
  // Held aside, so that a new object each render does not restart the motion.
  const framesRef = useRef(frames);
  framesRef.current = frames;

  useEffect(() => {
    const fromValue = valueRef.current;
    const toValue = target;
    const scheduler = framesRef.current;
    // A scheduler or clock that throws is left to propagate.
    const start = scheduler.now();

    let frameId = 0;

    const tick = (now: number) => {
      // A clock that jumps back holds the start, and one that answers nonsense
      // goes to the end, so the value never leaves the two it moves between.
      const elapsed = (now - start) / durationMs;
      const rawT = Number.isNaN(elapsed) ? 1 : Math.min(Math.max(elapsed, 0), 1);
      const easedT = easeInOutCubic(rawT);
      const nextValue = fromValue + (toValue - fromValue) * easedT;

      setAnimatedValue(nextValue);

      if (rawT < 1) {
        frameId = scheduler.request(tick);
      } else {
        valueRef.current = toValue;
      }
    };

    frameId = scheduler.request(tick);
    return () => scheduler.cancel(frameId);
  }, [target, durationMs]);

  return animatedValue;
}

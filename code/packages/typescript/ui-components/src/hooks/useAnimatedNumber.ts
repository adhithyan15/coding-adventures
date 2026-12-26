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
    // A host that cannot animate still has to show the right number.
    const arrive = () => {
      valueRef.current = toValue;
      setAnimatedValue(toValue);
    };
    const request = (callback: (time: number) => void): number => {
      try {
        return scheduler.request(callback);
      } catch {
        arrive();
        return 0;
      }
    };
    let start = 0;
    try {
      start = scheduler.now();
    } catch {
      start = Number.NaN; // goes to the end at the first frame
    }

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
        frameId = request(tick);
      } else {
        valueRef.current = toValue;
      }
    };

    frameId = request(tick);
    return () => {
      try {
        scheduler.cancel(frameId);
      } catch {
        // A frame that cannot be withdrawn finds its component gone.
      }
    };
  }, [target, durationMs]);

  return animatedValue;
}

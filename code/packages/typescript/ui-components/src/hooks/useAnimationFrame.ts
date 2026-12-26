/**
 * requestAnimationFrame hooks for smooth animations.
 *
 * Two hooks:
 *   - useAnimationFrame: low-level rAF loop with delta timing
 *   - useAutoStep: rate-limited stepping (N iterations/second)
 */

import { useRef, useEffect, useCallback } from "react";
import type { FrameScheduler } from "../ports.js";

/**
 * The longest step one frame is taken to be. A tab left hidden, or a clock
 * that jumps, would otherwise ask {@link useAutoStep} for millions of steps in
 * one turn (CWE-400, CWE-835).
 */
export const MAX_FRAME_DELTA_MS = 1000;

/**
 * Hook that calls a callback on each animation frame.
 *
 * Uses requestAnimationFrame for smooth, display-synced updates.
 * Automatically pauses when the tab is hidden.
 *
 * @param callback - Called each frame with elapsed time in ms since last frame.
 * @param active - Whether the animation loop is running.
 */
export function useAnimationFrame(
  frames: FrameScheduler,
  callback: (deltaMs: number) => void,
  active: boolean,
): void {
  const callbackRef = useRef(callback);
  const lastTimeRef = useRef<number>(0);
  const framesRef = useRef(frames);
  framesRef.current = frames;

  useEffect(() => {
    callbackRef.current = callback;
  }, [callback]);

  useEffect(() => {
    if (!active) return;

    const scheduler = framesRef.current;
    let frameId = 0;
    let stopped = false;
    // A scheduler that throws is left to propagate; having given no next
    // frame, it has also ended the loop.

    const tick = (timestamp: number) => {
      // A frame that could not be withdrawn may still arrive.
      if (stopped) return;
      const passed = lastTimeRef.current ? timestamp - lastTimeRef.current : 0;
      const delta = passed > 0 ? Math.min(passed, MAX_FRAME_DELTA_MS) : 0;
      lastTimeRef.current = timestamp;
      callbackRef.current(delta);
      frameId = scheduler.request(tick);
    };

    lastTimeRef.current = 0;
    frameId = scheduler.request(tick);

    return () => {
      // Set first, so that a cancel which throws still leaves the loop ended.
      stopped = true;
      scheduler.cancel(frameId);
    };
  }, [active]);
}

/**
 * Hook for auto-stepping at a configurable rate.
 *
 * Accumulates fractional steps across frames for smooth timing.
 * At 60fps with 100 steps/sec, executes ~1.67 steps per frame.
 *
 * @param stepFn - Function to execute each step.
 * @param stepsPerSecond - Target execution rate.
 * @param active - Whether auto-stepping is enabled.
 */
export function useAutoStep(
  frames: FrameScheduler,
  stepFn: () => void,
  stepsPerSecond: number,
  active: boolean,
): void {
  const accumulatorRef = useRef(0);

  const onFrame = useCallback(
    (deltaMs: number) => {
      const stepsThisFrame =
        (deltaMs / 1000) * stepsPerSecond + accumulatorRef.current;
      const wholeSteps = Math.floor(stepsThisFrame);
      accumulatorRef.current = stepsThisFrame - wholeSteps;

      for (let i = 0; i < wholeSteps; i++) {
        stepFn();
      }
    },
    [stepFn, stepsPerSecond],
  );

  useAnimationFrame(frames, onFrame, active);
}

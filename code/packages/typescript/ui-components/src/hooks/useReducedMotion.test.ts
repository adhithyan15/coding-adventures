/**
 * Tests for the useReducedMotion hook.
 *
 * This hook checks the `prefers-reduced-motion: reduce` media query
 * and keeps its return value in sync when the user's preference changes. The
 * media queries are passed in, so each test hands it a fake.
 */

import { describe, it, expect, afterEach } from "@coding-adventures/test-bootstrap";
import { renderHook, act, cleanup } from "@testing-library/react";
import { useReducedMotion } from "./useReducedMotion.js";
import { fakeMatchMedia } from "../testing/fakes.js";

afterEach(cleanup);

describe("useReducedMotion", () => {
  it("returns false when prefers-reduced-motion is not set", () => {
    /**
     * Default case: the user has no motion preference.
     * matchMedia("(prefers-reduced-motion: reduce)").matches is false.
     */
    const media = fakeMatchMedia(false);
    const { result } = renderHook(() => useReducedMotion(media));
    expect(result.current).toBe(false);
  });

  it("returns true when prefers-reduced-motion is reduce", () => {
    /**
     * The user has explicitly requested reduced motion in their OS settings.
     * Animations should be disabled or replaced with static alternatives.
     */
    const media = fakeMatchMedia(true);
    const { result } = renderHook(() => useReducedMotion(media));
    expect(result.current).toBe(true);
  });

  it("updates when the media query changes", () => {
    /**
     * The user can change their motion preference while the app is running
     * (e.g., toggling "Reduce motion" in System Preferences). The hook
     * subscribes to change events so it stays in sync.
     */
    const media = fakeMatchMedia(false);
    const { result, unmount } = renderHook(() => useReducedMotion(media));

    expect(result.current).toBe(false);

    /* Simulate the user enabling reduced motion */
    act(() => {
      media.set(true);
    });

    expect(result.current).toBe(true);
    unmount();
    expect(media.listeners()).toBe(0);
  });
});

/**
 * Hook to detect the user's motion preference.
 *
 * Checks the `prefers-reduced-motion: reduce` media query and
 * listens for changes. When reduced motion is preferred:
 *   - Particle animations should stop (set spawnRate to 0)
 *   - Show static indicators (arrows, labels) instead
 *   - CSS animations are already disabled via accessibility.css
 *
 * @returns true if the user prefers reduced motion
 */

import { useState, useEffect } from "react";
import type { MatchMedia } from "../ports.js";

const QUERY = "(prefers-reduced-motion: reduce)";

/**
 * @param matchMedia - The host's media queries. Where it throws, motion is not
 * reduced and no change is heard: a preference that cannot be read must not
 * take the page down with it.
 */
export function useReducedMotion(matchMedia: MatchMedia): boolean {
  const [prefersReduced, setPrefersReduced] = useState(() => {
    try {
      return matchMedia(QUERY).matches === true;
    } catch {
      return false;
    }
  });

  useEffect(() => {
    const handler = (e: { matches: boolean }) => setPrefersReduced(e.matches === true);
    try {
      const mediaQuery = matchMedia(QUERY);
      mediaQuery.addEventListener("change", handler);
      return () => mediaQuery.removeEventListener("change", handler);
    } catch {
      return undefined;
    }
  }, [matchMedia]);

  return prefersReduced;
}

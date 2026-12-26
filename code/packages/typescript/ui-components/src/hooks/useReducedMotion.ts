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
 * @param matchMedia - The host's media queries. What it throws is left to
 * propagate.
 */
export function useReducedMotion(matchMedia: MatchMedia): boolean {
  const [prefersReduced, setPrefersReduced] = useState(() => matchMedia(QUERY).matches === true);

  useEffect(() => {
    const handler = (e: { matches: boolean }) => setPrefersReduced(e.matches === true);
    const mediaQuery = matchMedia(QUERY);
    mediaQuery.addEventListener("change", handler);
    return () => mediaQuery.removeEventListener("change", handler);
  }, [matchMedia]);

  return prefersReduced;
}

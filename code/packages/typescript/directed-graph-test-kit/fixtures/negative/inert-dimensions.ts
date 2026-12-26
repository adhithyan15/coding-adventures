/**
 * inert-dimensions.ts -- a SABOTAGED kit: shattering turned off
 * =============================================================
 *
 * Negative control for VER37 section 5.7. These dimensions pass every error
 * and every meter report through untouched, so a kit built with them is the
 * plain package in a wrapper. It CONFORMS (it changes nothing), and it must
 * FAIL shatter coverage: that is what shows the coverage check can tell a
 * kit that shatters from one that does not.
 *
 * Never exported, never published: it lives outside `src/`.
 */

import type { Dimensions } from "../../src/dimensions.js";

export const inertDimensions: Dimensions = Object.freeze({
  error: (thrown: unknown): unknown => thrown,
  meter: (meter: (units: number) => void): ((units: number) => void) => meter,
});

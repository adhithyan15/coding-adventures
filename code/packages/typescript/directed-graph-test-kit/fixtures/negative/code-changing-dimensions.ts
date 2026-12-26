/**
 * code-changing-dimensions.ts -- a SABOTAGED kit that breaks a promise
 * ====================================================================
 *
 * Negative control for VER37 section 5.7. An error's code and class are
 * PROMISED, so a kit must never change them. This one throws a CycleError
 * in place of every refusal, whatever it was. It shatters plenty -- and must
 * FAIL conformance, which shows the conformance check compares codes and
 * classes rather than just "something was thrown".
 */

import { CycleError, DirectedGraphError } from "@coding-adventures/directed-graph";
import type { Dimensions } from "../../src/dimensions.js";

export const codeChangingDimensions: Dimensions = Object.freeze({
  error: (thrown: unknown): unknown => (thrown instanceof DirectedGraphError ? new CycleError() : thrown),
  meter: (meter: (units: number) => void): ((units: number) => void) => meter,
});

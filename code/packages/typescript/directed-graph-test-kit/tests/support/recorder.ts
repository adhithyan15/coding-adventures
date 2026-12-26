/**
 * recorder.ts -- a test registrar that keeps the bodies instead of running them
 * =============================================================================
 *
 * `shimSuite` takes the runner's `it` as a parameter. Handing it this
 * recorder instead lets a test run a shimmed body itself and look at how it
 * ended -- which is how the negative controls show that a test relying on
 * unpromised behaviour FAILS under the kit.
 */

import type { TestRegistrar } from "../../src/index.js";

export interface Recorder {
  readonly test: TestRegistrar;
  /** The body registered under `name`. */
  body(name: string): () => Promise<void>;
  /** Every name registered, in order. */
  readonly names: string[];
}

export function recorder(): Recorder {
  const bodies = new Map<string, () => Promise<void>>();
  const names: string[] = [];
  return {
    test: (name, body) => {
      names.push(name);
      bodies.set(name, body);
    },
    body: (name) => {
      const body = bodies.get(name);
      if (body === undefined) throw new Error(`no test registered as ${name}`);
      return body;
    },
    names,
  };
}

/** How a recorded body ended: "passed", or the error it failed with. */
export async function outcome(body: () => Promise<void>): Promise<"passed" | Error> {
  try {
    await body();
    return "passed";
  } catch (error) {
    return error as Error;
  }
}

/**
 * The ambient host services that the deploy and capability backends need,
 * declared as narrow interfaces so that callers can supply them.
 *
 * Why this exists: reading `process.env` or calling the global `fetch` deep
 * inside a function makes the dependency invisible and impossible to fail on
 * purpose.  Passing it in as a parameter lets the application wire the real
 * process, and lets a test wire a fake that is missing a token, refuses a
 * connection or returns half a response.
 *
 * This is a hand-written interim bridge (spec B06b, "Interim bridges").  It is
 * shaped after the `env.read` and `net.fetch` operations of the planned
 * TypeScript capability lane, which will generate it from
 * `required_capabilities.json`.
 */

export interface HostPorts {
  /** `env.read`: the value of one environment variable, if it is set. */
  readEnv(name: string): string | undefined;
  /** `net.fetch`: one HTTP request. */
  fetch: typeof globalThis.fetch;
}

/** The real process.  Only the application boundary (cli.ts, runtime.ts) wires it. */
export const processHostPorts: HostPorts = Object.freeze({
  readEnv: (name: string) => process.env[name],
  fetch: ((input, init) => globalThis.fetch(input, init)) as typeof globalThis.fetch,
});

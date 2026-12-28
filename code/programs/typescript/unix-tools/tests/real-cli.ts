/**
 * real-cli -- the one way these tests start a process (#24045).
 *
 * A child given no environment of its own gets the caller's: whatever the
 * developer's shell or the CI runner holds. That is not a harmless detail.
 * `env`, `xargs` and `df` start nothing when any variable fails to decode
 * (#24028), so one stray non-UTF-8 variable failed dozens of tests; a `PATH`
 * can put another program in front of `sh` or `df`; `NODE_OPTIONS` and
 * `LD_PRELOAD` change the process under test before it runs a line.
 *
 * So a child gets a small fixed environment, plus only what its test passes:
 *
 *     PATH    /usr/local/bin:/usr/bin:/bin
 *     HOME    the test's scratch directory (its `cwd`)
 *     LC_ALL  C
 *     TZ      UTC
 *
 * The loader, `tsx`, needs no variable to start. One thing is taken from the
 * parent, and only on Windows: `SystemRoot`, without which Node itself cannot
 * start there. (Node also adds `NODE_V8_COVERAGE` to any child's environment
 * when its own has one; that is for coverage and cannot be switched off here.)
 *
 * Name the program by an absolute path, or by a name found on that `PATH`.
 */

import { spawnSync, type SpawnSyncOptions, type SpawnSyncReturns } from "node:child_process";

export const TEST_PATH = "/usr/local/bin:/usr/bin:/bin";

/**
 * The environment a test's child is started with.
 *
 * @param home      The test's scratch directory.
 * @param extra     What this case adds or overrides.
 * @param parent    The environment of the process starting the child. It is a
 *                  parameter so a test can hand in a poisoned one.
 * @param platform  Likewise the platform.
 */
export function childEnvironment(
  home: string,
  extra: NodeJS.ProcessEnv = {},
  parent: NodeJS.ProcessEnv = process.env,
  platform: string = process.platform,
): NodeJS.ProcessEnv {
  return {
    PATH: TEST_PATH,
    HOME: home,
    LC_ALL: "C",
    TZ: "UTC",
    ...(platform === "win32" && parent.SystemRoot !== undefined
      ? { SystemRoot: parent.SystemRoot }
      : {}),
    ...extra,
  };
}

export interface RealOptions extends Omit<SpawnSyncOptions, "env" | "cwd"> {
  /** Where the child runs, and what its `HOME` is. */
  cwd: string;
  /** Variables for this case, over the fixed ones. */
  env?: NodeJS.ProcessEnv;
  /** See `childEnvironment`. */
  parent?: NodeJS.ProcessEnv;
}

/** `spawnSync`, with the environment above and nothing inherited. */
export function spawnReal(
  command: string,
  args: string[],
  options: RealOptions & { encoding: BufferEncoding },
): SpawnSyncReturns<string>;
export function spawnReal(command: string, args: string[], options: RealOptions): SpawnSyncReturns<Buffer>;
export function spawnReal(
  command: string,
  args: string[],
  options: RealOptions,
): SpawnSyncReturns<string | Buffer> {
  const { env, parent, ...rest } = options;
  return spawnSync(command, args, { ...rest, env: childEnvironment(options.cwd, env, parent) });
}

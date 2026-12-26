/**
 * # What the DOM preload checks before it furnishes a realm (BR05 §7.2)
 *
 * The DOM preload is the one file allowed to define globals. These are its
 * checks, each a plain function of its arguments, so that each can be tried
 * with a fake. Each returns nothing, or throws an error with fixed text.
 *
 * **This file is as trusted as the preload, and CI pins its exact bytes too**
 * (`monkey_patch_policy.py check-realm`). The preload imports it, so it runs
 * in the realm before any test, and nothing about the shape of these functions
 * would stop code here from doing whatever it liked. As defence in depth they
 * are given no realm to write to and the preload reads nothing back from
 * them.
 *
 * It must have no effect when imported, beyond freezing its own functions.
 */

const DOM_ENV = "@coding-adventures/dom-env";
const ISOLATION: readonly string[] = ["--experimental-test-isolation", "--test-isolation"];

/**
 * Without a process per test file, files would share one document. Node takes
 * the flag as `--x=none` or `--x none`, and reads `_` in its name as `-`.
 */
export function refuseSharedRealm(execArgv: readonly string[]): void {
  const shared = execArgv.some((arg, i) => {
    const at = arg.indexOf("=");
    const flag = (at < 0 ? arg : arg.slice(0, at)).replaceAll("_", "-");
    return ISOLATION.includes(flag) && (at < 0 ? execArgv[i + 1] : arg.slice(at + 1)) === "none";
  });
  if (shared) throw new Error("--dom needs a realm for each test file: remove test isolation 'none'");
}

/** Globals are defined once; a DOM already there is someone else's. */
export function refuseExistingDom(hasWindow: boolean, hasDocument: boolean): void {
  if (hasWindow || hasDocument) throw new Error("--dom: a window or document is already defined");
}

/**
 * The package under test must itself depend on the sibling `dom-env`, by a
 * `file:` path. `resolve` turns that path into an absolute one. A manifest
 * that does not parse lacks it too, and none of its text is repeated: it may
 * not be a manifest at all.
 */
export function requireDomEnvDependency(manifest: string, sibling: string, resolve: (path: string) => string): void {
  let parsed: unknown;
  try {
    parsed = JSON.parse(manifest);
  } catch {
    parsed = undefined;
  }
  const specifier = [own(parsed, "dependencies"), own(parsed, "devDependencies")]
    .map((table) => own(table, DOM_ENV))
    .find((value) => value !== undefined);
  if (typeof specifier !== "string" || !specifier.startsWith("file:") || resolve(specifier.slice(5)) !== sibling) {
    throw new Error(`--dom: package.json must depend on ${DOM_ENV} as a file: path to the repository's own`);
  }
}

function own(table: unknown, key: string): unknown {
  return typeof table === "object" && table !== null && Object.hasOwn(table, key)
    ? (table as Record<string, unknown>)[key]
    : undefined;
}

/**
 * `environment` must offer nothing but `names` and `withheld`, and each of
 * `names` as a data property: nothing new arrives unnoticed, and no getter is
 * run.
 */
export function refuseOtherNames(environment: object, names: readonly string[], withheld: readonly string[]): void {
  const expected = new Set([...names, ...withheld]);
  if (
    Reflect.ownKeys(environment).some((key) => typeof key !== "string" || !expected.has(key)) ||
    !names.every((name) => "value" in (Object.getOwnPropertyDescriptor(environment, name) ?? {}))
  ) {
    throw new Error("--dom: dom-env does not offer exactly the names the preload lists, as plain values");
  }
}

Object.freeze(refuseSharedRealm);
Object.freeze(refuseExistingDom);
Object.freeze(requireDomEnvDependency);
Object.freeze(refuseOtherNames);

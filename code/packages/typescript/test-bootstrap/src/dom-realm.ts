/**
 * # What the DOM preload checks before it furnishes a realm (BR05 §7.2)
 *
 * The DOM preload is the one file allowed to define globals, and CI
 * pins its bytes. Everything here is a plain function of its arguments, so
 * each refusal can be tested with a fake. None of them can widen what the
 * preload installs: the list of names and the shape of every descriptor stay
 * in the pinned file.
 *
 * Messages are fixed text, apart from names taken from the preload's own list.
 */

const DOM_ENV = "@coding-adventures/dom-env";

/**
 * Without a process per test file, files would share one document. Node takes
 * the flag as `--x=none` or `--x none`.
 */
export function refuseSharedRealm(execArgv: readonly string[]): void {
  const flags = ["--experimental-test-isolation", "--test-isolation"];
  const shared = execArgv.some(
    (arg, i) => flags.some((flag) => arg === `${flag}=none` || (arg === flag && execArgv[i + 1] === "none")),
  );
  if (shared) throw new Error("--dom needs a realm for each test file: remove test isolation 'none'");
}

/** Globals are defined once; a DOM already there is someone else's. */
export function refuseExistingDom(global: object): void {
  if ("window" in global || "document" in global) throw new Error("--dom: a window or document is already defined");
}

/**
 * The package under test must itself depend on the sibling `dom-env`, by a
 * `file:` path. `resolve` turns that path into an absolute one.
 */
export function requireDomEnvDependency(manifest: string, sibling: string, resolve: (path: string) => string): void {
  const parsed: unknown = JSON.parse(manifest);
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
 * The values of `names` in `environment`, which must hold exactly those and
 * `withheld`, each as a data property: no getter is run, and nothing new
 * arrives unnoticed.
 */
export function valuesOf(
  environment: object,
  names: readonly string[],
  withheld: readonly string[],
): readonly (readonly [string, unknown])[] {
  const expected = new Set([...names, ...withheld]);
  const extra = Reflect.ownKeys(environment).filter((key) => typeof key !== "string" || !expected.has(key));
  if (extra.length > 0) throw new Error(`--dom: dom-env offers ${extra.length} name(s) the preload does not list`);
  return names.map((name) => {
    const found = Object.getOwnPropertyDescriptor(environment, name);
    if (found === undefined || !("value" in found)) throw new Error(`--dom: dom-env has no plain value for ${name}`);
    return [name, found.value] as const;
  });
}

Object.freeze(refuseSharedRealm);
Object.freeze(refuseExistingDom);
Object.freeze(requireDomEnvDependency);
Object.freeze(valuesOf);

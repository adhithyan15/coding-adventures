import { closeSync, constants, fstatSync, lstatSync, openSync, readSync, realpathSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import type { DocShardPlan } from "./doc-shard.js";
import type { DocShardCheckout } from "./operations.js";

const MAX_BINDING_BYTES = 1024 * 1024;
const WINDOWS_DEVICE = /^(?:CON|PRN|AUX|NUL|COM[0-9¹²³]|LPT[0-9¹²³]|CONIN\$|CONOUT\$|CLOCK\$)(?:\..*)?$/iu;
const PLAN_KEYS = new Set(["path", "headingLevel", "newestFirst", "appendOnly", "entryShape"]);
const ENTRY_SHAPES = new Set(["heading", "bullet", "table-row"]);

function record(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function invalidBinding(): never {
  throw new Error("invalid checkout binding");
}

function registeredPath(value: unknown): value is string {
  return typeof value === "string" && value.endsWith(".md") && value.split("/").every((part) =>
    /^[A-Za-z0-9_][A-Za-z0-9._-]*$/.test(part) && !part.endsWith(".") && !WINDOWS_DEVICE.test(part),
  );
}

/** The binding file sits at the checkout root. Its plans name paths relative
 * to that directory and cannot add a second root or a disallowed path shape. */
export function loadDocShardCheckout(bindingPath: string): DocShardCheckout {
  const path = resolve(bindingPath);
  const root = realpathSync(dirname(path));
  const manifest = join(root, basename(path));
  const original = lstatSync(manifest);
  if (!original.isFile() || original.size > MAX_BINDING_BYTES) return invalidBinding();
  // Node can omit the Unix-only flags. An absent flag contributes zero to the bitmask.
  const descriptor = openSync(manifest, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  let contents: unknown;
  try {
    const stat = fstatSync(descriptor);
    if (!stat.isFile() || stat.dev !== original.dev || stat.ino !== original.ino || stat.size > MAX_BINDING_BYTES) {
      return invalidBinding();
    }
    const buffer = new Uint8Array(stat.size + 1);
    let length = 0;
    while (length < buffer.length) {
      const count = readSync(descriptor, buffer, length, buffer.length - length, null);
      if (count === 0) break;
      length += count;
    }
    if (length !== stat.size) return invalidBinding();
    try {
      contents = JSON.parse(new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(buffer.subarray(0, length)));
    } catch {
      return invalidBinding();
    }
  } finally {
    closeSync(descriptor);
  }

  if (!record(contents) || contents.version !== 1 || !Array.isArray(contents.plans) ||
      contents.plans.length === 0 || Object.keys(contents).length !== 2) return invalidBinding();
  const names = new Set<string>();
  const plans: DocShardPlan[] = [];
  for (const plan of contents.plans) {
    if (!record(plan) || Object.keys(plan).some((key) => !PLAN_KEYS.has(key))) return invalidBinding();
    const { path, headingLevel, newestFirst, appendOnly, entryShape } = plan;
    if (!registeredPath(path) || (headingLevel !== 2 && headingLevel !== 3) ||
        typeof newestFirst !== "boolean" || (appendOnly !== undefined && typeof appendOnly !== "boolean") ||
        (entryShape !== undefined && (typeof entryShape !== "string" || !ENTRY_SHAPES.has(entryShape)))) {
      return invalidBinding();
    }
    const key = path.toLowerCase();
    if (names.has(key)) return invalidBinding();
    names.add(key);
    plans.push(Object.freeze({
      path, headingLevel, newestFirst,
      ...(appendOnly === undefined ? {} : { appendOnly }),
      ...(entryShape === undefined ? {} : { entryShape: entryShape as NonNullable<DocShardPlan["entryShape"]> }),
    }));
  }
  return Object.freeze({ root, plans: Object.freeze(plans) });
}

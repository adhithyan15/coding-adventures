/**
 * The closed Spec 13 taxonomy: which category:action pairs exist, and the
 * closed target grammars of the device categories and `web-storage:`.
 *
 * ```text
 *   audio, gpu               "default", a label, or "*"
 *   clipboard, notification  "default"
 *   bluetooth                "service:<uuid>", a label, or "*"
 *   hid                      "<vid>:<pid>", "usage:<page>:<id>", or "*"
 *   serial                   a label, "COM<n>", or a /dev/ path or glob
 *   fs "web-storage:<name>"  read and write only
 * ```
 *
 * A label is chosen by the application. It holds no `/`, `\`, `:` or `*`, so
 * it can never be mistaken for a path, a `host:port` or a pattern.
 */

import type { CapabilityAction, CapabilityCategory } from "./types.js";

/** Freeze a table and each of its rows, so no importer can widen it. */
function deepFreeze<T extends Record<string, readonly string[]>>(table: T): Readonly<T> {
  Object.values(table).forEach((row) => Object.freeze(row));
  return Object.freeze(table);
}

export const CAPABILITY_TAXONOMY: Readonly<
  Record<CapabilityCategory, readonly CapabilityAction[]>
> = deepFreeze({
  fs: ["read", "write", "create", "delete", "list"],
  net: ["connect", "listen", "dns"],
  proc: ["exec", "fork", "signal"],
  env: ["read", "write"],
  ffi: ["call", "load"],
  time: ["read", "sleep"],
  stdin: ["read"],
  stdout: ["write"],
  rand: ["read"],
  thread: ["spawn", "message"],
  ui: ["read", "write", "event"],
  audio: ["write"],
  clipboard: ["read", "write"],
  gpu: ["exec"],
  serial: ["read", "write"],
  bluetooth: ["list", "connect"],
  hid: ["list", "connect"],
  notification: ["write"],
});

export const WEB_STORAGE_PREFIX = "web-storage:";

const DEVICE_CATEGORIES: ReadonlySet<string> = new Set([
  "audio",
  "clipboard",
  "gpu",
  "serial",
  "bluetooth",
  "hid",
  "notification",
]);

export function isDeviceCategory(category: string): boolean {
  return DEVICE_CATEGORIES.has(category);
}

export function isValidPair(category: string, action: string): boolean {
  return (
    Object.hasOwn(CAPABILITY_TAXONOMY, category) &&
    (CAPABILITY_TAXONOMY[category as CapabilityCategory] as readonly string[]).includes(action)
  );
}

// Without the `m` flag, `$` matches only at the true end of a string.
const NAME = /^[A-Za-z0-9._-]+$/;
const LABEL = /^[A-Za-z0-9][A-Za-z0-9._-]*$/;
const SERVICE_UUID =
  /^service:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const HID_ID = /^(usage:)?[0-9a-f]{4}:[0-9a-f]{4}$/;

/**
 * `tty` or `cu.`, at least one more character, then `*`s separated by
 * literals. Checked by splitting, so no regular expression can backtrack.
 */
function isSerialGlob(segment: string): boolean {
  const prefix = ["tty", "cu."].find((candidate) => segment.startsWith(candidate));
  if (prefix === undefined) return false;
  const pieces = segment.slice(prefix.length).split("*");
  return (
    pieces.length > 1 &&
    pieces.slice(0, -1).every((piece) => piece !== "") &&
    pieces.every((piece) => piece === "" || NAME.test(piece))
  );
}

/** An absolute `/dev/` path, or one whose final segment is a restricted glob. */
function isSerialPath(target: string): boolean {
  if (!target.startsWith("/dev/")) return false;
  const segments = target.slice("/dev/".length).split("/");
  return segments.every((segment, index) => {
    if (segment === "" || segment === "." || segment === "..") return false;
    return NAME.test(segment) || (index === segments.length - 1 && isSerialGlob(segment));
  });
}

/**
 * Whether `target` fits the grammar of `category:action`. Categories without a
 * closed grammar accept any target here.
 */
export function isValidTarget(category: string, action: string, target: string): boolean {
  const named = LABEL.test(target) && target !== "default";
  switch (category) {
    case "audio":
    case "gpu":
      return target === "*" || LABEL.test(target);
    case "clipboard":
    case "notification":
      return target === "default";
    case "bluetooth":
      return target === "*" || named || SERVICE_UUID.test(target);
    case "hid":
      return target === "*" || HID_ID.test(target);
    case "serial":
      // "COM<n>" is itself label-shaped.
      return named || isSerialPath(target);
    case "fs":
      if (!target.startsWith(WEB_STORAGE_PREFIX)) return true;
      return (
        (action === "read" || action === "write") &&
        NAME.test(target.slice(WEB_STORAGE_PREFIX.length))
      );
    default:
      return true;
  }
}

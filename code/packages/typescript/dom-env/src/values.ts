/**
 * # Value sanitization
 *
 * Each input type that keeps its own value cleans what it is given, as the
 * HTML standard says. A value that does not fit the type is not an error: it
 * becomes the empty string, or for `range` and `color` a default.
 *
 * ```text
 *   type="number"   "1.5e3" stays      "abc"     ──► ""
 *   type="date"     "2024-02-29" stays "2023-02-29" ──► ""
 *   type="range"    "250" (max 100)    ──► "100"
 * ```
 *
 * Everything is scanned by plain loops, never a regular expression
 * (CWE-1333), and no clock or calendar object is needed.
 */
import { asciiLower, isAsciiSpace } from "./names.js";

/** How `value` behaves for an input type (HTML "value modes"). */
export type ValueMode = "value" | "default" | "default/on" | "filename";

/** A `Map`, so that `type="constructor"` is only an unknown type (CWE-1321). */
const MODES: ReadonlyMap<string, ValueMode> = new Map<string, ValueMode>([
  ...["text", "search", "tel", "url", "email", "password", "date", "month", "week", "time", "datetime-local"].map(
    (type) => [type, "value"] as const,
  ),
  ...["number", "range", "color"].map((type) => [type, "value"] as const),
  ...["hidden", "submit", "image", "reset", "button"].map((type) => [type, "default"] as const),
  ["checkbox", "default/on"],
  ["radio", "default/on"],
  ["file", "filename"],
]);

/** The input type a `type` attribute means: unknown and absent are `text`. */
export function inputType(attribute: string | null): string {
  const type = asciiLower(attribute ?? "");
  return MODES.has(type) ? type : "text";
}

export const modeOf = (type: string): ValueMode => MODES.get(type)!;

/** CR, and CR LF, become LF. */
export function normalizeNewlines(text: string): string {
  return text.split("\r\n").join("\n").split("\r").join("\n");
}

const stripNewlines = (text: string): string => text.split("\r").join("").split("\n").join("");

function trim(text: string): string {
  let from = 0;
  let to = text.length;
  while (from < to && isAsciiSpace(text.charCodeAt(from))) from++;
  while (to > from && isAsciiSpace(text.charCodeAt(to - 1))) to--;
  return text.slice(from, to);
}

/** Leading and trailing ASCII space removed, inner runs made one space. */
export function collapseSpace(text: string): string {
  const words: string[] = [];
  let start = 0;
  for (let i = 0; i <= text.length; i++) {
    if (i < text.length && !isAsciiSpace(text.charCodeAt(i))) continue;
    if (i > start) words.push(text.slice(start, i));
    start = i + 1;
  }
  return words.join(" ");
}

/** The index after the digits that start at `from`. */
function digits(text: string, from: number): number {
  let i = from;
  while (text[i] >= "0" && text[i] <= "9") i++;
  return i;
}

/** A "valid floating-point number": `-?(d+(.d+)?|.d+)([eE][+-]?d+)?`, finite. */
export function parseNumber(text: string): number | null {
  let i = text[0] === "-" ? 1 : 0;
  const whole = digits(text, i);
  let some = whole > i;
  i = whole;
  if (text[i] === ".") {
    const end = digits(text, i + 1);
    if (end === i + 1) return null;
    some = true;
    i = end;
  }
  if (some && (text[i] === "e" || text[i] === "E")) {
    const sign = text[i + 1] === "+" || text[i + 1] === "-" ? i + 2 : i + 1;
    const end = digits(text, sign);
    if (end === sign) return null;
    i = end;
  }
  const value = Number(text);
  return some && i === text.length && Number.isFinite(value) ? value : null;
}

/** Exactly `count` digits at `from`, between `low` and `high`; else `null`. */
function field(text: string, from: number, count: number, low: number, high: number): number | null {
  if (digits(text, from) !== from + count) return null;
  const value = Number(text.slice(from, from + count));
  return value >= low && value <= high ? value : null;
}

/** Four or more digits, above zero, then what follows them. */
function year(text: string): [number, number] | null {
  const end = digits(text, 0);
  const value = Number(text.slice(0, end));
  return end >= 4 && value > 0 && Number.isSafeInteger(value) ? [value, end] : null;
}

const isLeap = (y: number): boolean => y % 4 === 0 && (y % 100 !== 0 || y % 400 === 0);

/** `yyyy-mm`, then the index after it. */
function month(text: string): [number, number, number] | null {
  const found = year(text);
  if (found === null || text[found[1]] !== "-") return null;
  const value = field(text, found[1] + 1, 2, 1, 12);
  return value === null ? null : [found[0], value, found[1] + 3];
}

function isDate(text: string): boolean {
  const found = month(text);
  if (found === null || text[found[2]] !== "-") return false;
  const [y, m, at] = found;
  const days = m === 2 ? (isLeap(y) ? 29 : 28) : m === 4 || m === 6 || m === 9 || m === 11 ? 30 : 31;
  return field(text, at + 1, 2, 1, days) !== null && text.length === at + 3;
}

/** A year has a week 53 if it starts on a Thursday, or a leap one on Wednesday. */
function isWeek(text: string): boolean {
  const found = year(text);
  if (found === null || text[found[1]] !== "-" || text[found[1] + 1] !== "W") return false;
  const [y, at] = found;
  const last = y - 1;
  const firstDay = (1 + 5 * (last % 4) + 4 * (last % 100) + 6 * (last % 400)) % 7;
  const weeks = firstDay === 4 || (firstDay === 3 && isLeap(y)) ? 53 : 52;
  return field(text, at + 2, 2, 1, weeks) !== null && text.length === at + 4;
}

/** `hh:mm`, `hh:mm:ss` or `hh:mm:ss.fff`. */
function isTime(text: string): boolean {
  if (field(text, 0, 2, 0, 23) === null || text[2] !== ":" || field(text, 3, 2, 0, 59) === null) return false;
  if (text.length === 5) return true;
  if (text[5] !== ":" || field(text, 6, 2, 0, 59) === null) return false;
  if (text.length === 8) return true;
  const end = digits(text, 9);
  return text[8] === "." && end > 9 && end <= 12 && end === text.length;
}

function isColor(text: string): boolean {
  if (text.length !== 7 || text[0] !== "#") return false;
  for (let i = 1; i < 7; i++) if (!"0123456789abcdefABCDEF".includes(text[i])) return false;
  return true;
}

/** The attributes that bound a `range`. */
export interface RangeLimits {
  readonly min: string | null;
  readonly max: string | null;
  readonly step: string | null;
  readonly value: string | null;
}

/** A `range` always holds a number inside its limits and on a step. */
function inRange(text: string, limits: RangeLimits): string {
  const min = parseNumber(limits.min ?? "") ?? 0;
  const max = parseNumber(limits.max ?? "") ?? 100;
  const stated = parseNumber(limits.step ?? "");
  const step = limits.step !== null && asciiLower(limits.step) === "any" ? null : stated !== null && stated > 0 ? stated : 1;
  const middle = max < min ? min : min + (max - min) / 2;
  let value = Math.max(min, Math.min(parseNumber(text) ?? middle, Math.max(min, max)));
  if (step !== null) {
    const base = parseNumber(limits.min ?? "") ?? parseNumber(limits.value ?? "") ?? 0;
    const steps = (value - base) / step;
    if (Math.abs(steps - Math.round(steps)) > 1e-7) {
      value = base + Math.round(steps) * step;
      if (value > max) value -= step;
      value = Number(value.toPrecision(15)); // 0.1 * 3 is 0.3 again
    }
  }
  return String(value);
}

/** Clean `text` for an input of `type`, which keeps its own value. */
export function sanitize(type: string, text: string, limits: RangeLimits): string {
  switch (type) {
    case "url":
    case "email":
      return trim(stripNewlines(text));
    case "number":
      return parseNumber(text) === null ? "" : text;
    case "range":
      return inRange(text, limits);
    case "color":
      return isColor(text) ? asciiLower(text) : "#000000";
    case "date":
      return isDate(text) ? text : "";
    case "month":
      return month(text)?.[2] === text.length ? text : "";
    case "week":
      return isWeek(text) ? text : "";
    case "time":
      return isTime(text) ? text : "";
    case "datetime-local": {
      const at = Math.max(text.indexOf("T"), text.indexOf(" "));
      const [date, time] = [text.slice(0, at), text.slice(at + 1)];
      return at > 0 && isDate(date) && isTime(time) ? `${date}T${time}` : "";
    }
    default:
      return stripNewlines(text);
  }
}

for (const helper of [inputType, modeOf, normalizeNewlines, stripNewlines, trim, collapseSpace, digits, parseNumber]) {
  Object.freeze(helper);
}
for (const helper of [field, year, isLeap, month, isDate, isWeek, isTime, isColor, inRange, sanitize]) {
  Object.freeze(helper);
}

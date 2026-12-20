/**
 * # A small byte boundary, not a host loader
 *
 * Adapt the pure Reader technique in warrant-corpus/src/jsonio.ts, without
 * importing that module's filesystem/path/crypto functions. D21c chooses much
 * smaller fixed byte/depth/node budgets. Every value and object key is charged
 * before adding it; a scalar does not add a container level. Duplicate names
 * are compared after escape decoding, and null-prototype objects hold data.
 *
 * These checks depend on intact VM intrinsics. They do not establish sandbox,
 * cold-import, compiler origin or capability qualification evidence.
 */
import { refuse } from "./errors.js";

export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

// Read native slots, never caller-defined .length/.buffer/iteration properties.
// isView rejects Proxy wrappers before getPrototypeOf is reached. The byte cap
// is checked before the owned copy is allocated; shared buffers are refused.
const nativeArray = Object.getPrototypeOf(Uint8Array.prototype);
const nativeElementKind = Object.getOwnPropertyDescriptor(nativeArray, Symbol.toStringTag)!.get!;
const nativeLength = Object.getOwnPropertyDescriptor(nativeArray, "byteLength")!.get!;
const nativeBuffer = Object.getOwnPropertyDescriptor(nativeArray, "buffer")!.get!;
const ordinaryBufferLength = Object.getOwnPropertyDescriptor(ArrayBuffer.prototype, "byteLength")!.get!;

function ownBytes(input: Uint8Array): Uint8Array {
  if (!ArrayBuffer.isView(input) || Object.getPrototypeOf(input) !== Uint8Array.prototype) refuse("input");
  // A different view can adopt this prototype. The native tag getter reads
  // internal element kind without invoking a caller-owned Symbol.toStringTag.
  // Check it BEFORE any getter that rejects DataView, or conversion that would
  // reinterpret Number elements / throw on BigInt-content views.
  if (Reflect.apply(nativeElementKind, input, []) !== "Uint8Array") refuse("input");
  const size: number = Reflect.apply(nativeLength, input, []);
  if (size < 1 || size > 16384) refuse("input");
  const buffer: unknown = Reflect.apply(nativeBuffer, input, []);
  // instanceof follows a mutable prototype chain. The ordinary-buffer getter
  // checks the internal brand even if a caller has changed its own buffer's
  // prototype; a SharedArrayBuffer must remain unsupported.
  try { Reflect.apply(ordinaryBufferLength, buffer, []); }
  catch { refuse("input"); }
  // The typed-array constructor's typed-array branch copies internal slots,
  // including when the input owns deceptive property/iterator callbacks.
  return new Uint8Array(input);
}

const UNPAIRED = /[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/;
const ESCAPES: Readonly<Record<string, string>> = Object.freeze({
  '"': '"', "\\": "\\", "/": "/", b: "\b", f: "\f", n: "\n", r: "\r", t: "\t",
});

class Reader {
  private at = 0;
  private nodes = 0;

  constructor(private readonly text: string) {}

  parse(): Json {
    const value = this.value(0);
    this.space();
    if (this.at !== this.text.length) refuse("input");
    return value;
  }

  private tick(): void {
    if (++this.nodes > 1024) refuse("input");
  }

  private space(): void {
    while (this.at < this.text.length && " \t\r\n".includes(this.text.charAt(this.at))) this.at++;
  }

  private expect(literal: string): void {
    if (!this.text.startsWith(literal, this.at)) refuse("input");
    this.at += literal.length;
  }

  private value(depth: number): Json {
    this.space();
    this.tick();
    const char = this.text.charAt(this.at);
    if (char === "{") return this.object(depth);
    if (char === "[") return this.array(depth);
    if (char === '"') return this.string();
    if (char === "t") { this.expect("true"); return true; }
    if (char === "f") { this.expect("false"); return false; }
    if (char === "n") { this.expect("null"); return null; }
    return this.number();
  }

  private number(): number {
    const start = this.at;
    if (this.text.charAt(this.at) === "-") this.at++;
    const first = this.text.charAt(this.at);
    if (first === "0") this.at++;
    else {
      if (first < "1" || first > "9") refuse("input");
      do { this.at++; } while (this.text.charAt(this.at) >= "0" && this.text.charAt(this.at) <= "9");
    }
    if (".eE".includes(this.text.charAt(this.at)) && this.at < this.text.length) refuse("input");
    const literal = this.text.slice(start, this.at);
    if (literal.length > 17) refuse("input");
    const value = Number(literal);
    if (!Number.isSafeInteger(value) || Object.is(value, -0)) refuse("input");
    return value;
  }

  private string(): string {
    this.at++;
    let out = "";
    for (;;) {
      if (this.at >= this.text.length) refuse("input");
      const char = this.text.charAt(this.at++);
      if (char === '"') {
        if (UNPAIRED.test(out)) refuse("input");
        return out;
      }
      if (char < " ") refuse("input");
      if (char !== "\\") { out += char; continue; }
      const escape = this.text.charAt(this.at++);
      if (escape === "u") {
        const hex = this.text.slice(this.at, this.at + 4);
        if (!/^[a-fA-F0-9]{4}$/.test(hex)) refuse("input");
        out += String.fromCharCode(parseInt(hex, 16));
        this.at += 4;
      } else {
        // Own-property lookup matters: an inherited name is never an escape.
        if (!Object.hasOwn(ESCAPES, escape)) refuse("input");
        out += ESCAPES[escape];
      }
    }
  }

  private array(depth: number): Json[] {
    if (depth >= 8) refuse("input");
    this.at++;
    const result: Json[] = [];
    this.space();
    if (this.text.charAt(this.at) === "]") { this.at++; return result; }
    for (;;) {
      result.push(this.value(depth + 1));
      this.space();
      const char = this.text.charAt(this.at++);
      if (char === "]") return result;
      if (char !== ",") refuse("input");
    }
  }

  private object(depth: number): Json {
    if (depth >= 8) refuse("input");
    this.at++;
    const result: { [key: string]: Json } = Object.create(null);
    this.space();
    if (this.text.charAt(this.at) === "}") { this.at++; return result; }
    for (;;) {
      this.space();
      if (this.text.charAt(this.at) !== '"') refuse("input");
      this.tick();
      const key = this.string();
      if (Object.hasOwn(result, key)) refuse("input");
      this.space();
      if (this.text.charAt(this.at++) !== ":") refuse("input");
      result[key] = this.value(depth + 1);
      this.space();
      const char = this.text.charAt(this.at++);
      if (char === "}") return result;
      if (char !== ",") refuse("input");
    }
  }
}

export function parseBytes(input: Uint8Array): Json {
  const bytes = ownBytes(input);
  let text: string;
  try { text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes); }
  catch { refuse("input"); }
  return new Reader(text).parse();
}

/** Only called after closed-shape validation; all admitted object keys are ASCII. */
export function canonical(value: Json): string {
  function write(item: Json): string {
    if (Array.isArray(item)) return "[" + item.map(write).join(",") + "]";
    if (item !== null && typeof item === "object") {
      return "{" + Object.keys(item).sort().map(key => JSON.stringify(key) + ":" + write(item[key])).join(",") + "}";
    }
    return JSON.stringify(item);
  }
  return write(value) + "\n";
}

Object.freeze(parseBytes);
Object.freeze(canonical);

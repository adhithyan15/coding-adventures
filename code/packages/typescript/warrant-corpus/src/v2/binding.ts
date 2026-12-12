/**
 * # The Warrant v2 binding parser and validator (VER04r sections 7.1 and 16.19)
 *
 * Binding bytes are data, never code. Parsing is deliberately split into a
 * bounded byte/line phase and a whole-file/corpus/host validation phase so the
 * observable three-phase refusal order is preserved. The parser's AST stays in
 * a private WeakMap: callers receive an opaque handle, not mutable syntax.
 */
import { KitError } from "./errors.ts";
import { readOp, type OpSig } from "./ir.ts";
import { isName, parseType, readTypeTable, type Ty, type TypeTable } from "./types.ts";

export const MAX_BINDING_BYTES = 65_536;

export type BindingReason =
  | "too-large" | "invalid-utf8" | "bom" | "cr" | "control-character"
  | "syntax" | "unknown-directive" | "duplicate-directive" | "bad-value" | "op-key"
  | "missing-directive" | "level-unknown" | "level-implication"
  | "values-name" | "values-representation" | "values-missing"
  | "type-unknown" | "type-shape" | "type-missing"
  | "op-unknown" | "op-missing" | "export-missing" | "export-unknown"
  | "args" | "ret" | "width" | "errors-form" | "errors-missing"
  | "errors-unexpected" | "errors-case" | "errors-incomplete"
  | "discriminator-shared" | "discriminator-bare" | "discriminator-unknown"
  | "err-any-multi" | "panics-form" | "inout-param" | "inout-form" | "fresh";

export const REASONS: readonly BindingReason[] = Object.freeze([
  "too-large", "invalid-utf8", "bom", "cr", "control-character",
  "syntax", "unknown-directive", "duplicate-directive", "bad-value", "op-key",
  "missing-directive", "level-unknown", "level-implication", "values-name", "values-representation", "values-missing",
  "type-unknown", "type-shape", "type-missing", "op-unknown", "op-missing", "export-missing", "export-unknown",
  "args", "ret", "width", "errors-form", "errors-missing", "errors-unexpected", "errors-case", "errors-incomplete",
  "discriminator-shared", "discriminator-bare", "discriminator-unknown", "err-any-multi", "panics-form",
  "inout-param", "inout-form", "fresh",
]);

export class BindingInvalid extends Error {
  readonly code = "BindingInvalid" as const;
  readonly reason: BindingReason;
  constructor(reason: BindingReason) {
    super(`BindingInvalid: ${reason}`);
    this.name = "BindingInvalid";
    this.reason = reason;
  }
}

/** Programmer/API misuse; not one of the Warrant binding refusal reasons. */
export class BindingArgumentError extends TypeError {
  readonly code = "BindingArgumentError" as const;
  constructor() {
    super("invalid binding parser or validation argument");
    this.name = "BindingArgumentError";
  }
}

export interface V2BindingCorpus {
  readonly types: unknown;
  readonly ops: unknown;
}
export interface V2BindingHost {
  readonly values: Readonly<Record<string, readonly string[]>>;
  readonly exports: readonly string[];
  readonly discriminators: readonly string[];
  readonly immutable: readonly string[];
}

declare const parsedV2BindingBrand: unique symbol;
/** Opaque identity minted by parseV2Binding; parsed state is not exposed. */
export interface ParsedV2Binding { readonly [parsedV2BindingBrand]: true }
export type NormalizedV2Binding = {
  lane: string;
  package: string;
  module: string;
  import: string;
  source: string;
  depth: "full" | "slim";
  seed: string;
  levels: string[];
  values: Record<string, string>;
  types: Record<string, { host: string; fields?: string[]; ctors?: string[] }>;
  ops: Record<string, Record<string, unknown>>;
};

interface BindingLine { readonly directive: string; readonly args: readonly string[]; readonly options?: ReadonlyMap<string, string> }
interface ParsedState { readonly single: ReadonlyMap<string, string>; readonly values: readonly string[]; readonly types: readonly BindingLine[]; readonly ops: readonly BindingLine[] }
const parsedStates = new WeakMap<object, ParsedState>();
const validatedHosts = new WeakSet<object>();
const ONE_ARG = new Set(["lane", "package", "module", "import", "source", "seed", "depth", "levels"]);
const LEVELS = new Set(["ir.core", "ir.fixed", "ir.tuple", "ir.data", "ir.seq", "ir.list", "ir.inout.records"]);
const VALUE_NAMES = new Set(["Bool", "U8", "U16", "U32", "U64", "I8", "I16", "I32", "I64", "Nat", "Bytes", "List", "Option", "Tuple"]);
const VALUE_ORDER = ["Bool", "U8", "U16", "U32", "U64", "I8", "I16", "I32", "I64", "Nat", "Bytes", "List", "Option", "Tuple"] as const;
const TYPE_KEYS = new Set(["host", "fields", "ctors"]);
const OP_KEYS = new Set(["export", "args", "ret", "width", "errors", "error", "err_any", "inout", "fresh"]);
const ONE_LINE_DIRECTIVES = new Set(ONE_ARG);
const SOURCE_PART = /^[^/\\:]+$/;
const PACKAGE = /^[A-Za-z0-9][A-Za-z0-9_.-]*$/;
const LANE = /^[a-z][a-z0-9]*$/;
const MODULE = /^[A-Za-z_][A-Za-z0-9_]*$/;
const HOST_NAME = /^[A-Za-z_][A-Za-z0-9_]*$/;
const BARE_DISCRIMINATORS = new Set(["Error", "Exception", "BaseException"]);
const MAX_CONTEXT_NODES = 65_536;
const MAX_CONTEXT_TEXT = 1_048_576;

function invalid(reason: BindingReason): never { throw new BindingInvalid(reason); }
function argument(): never { throw new BindingArgumentError(); }
function record(value: unknown): value is Record<string, unknown> {
  try {
    return typeof value === "object" && value !== null && !Array.isArray(value);
  } catch { return false; }
}
function ownRecord(value: unknown): Record<string, unknown> {
  try {
    if (!record(value)) return argument();
    const proto = Object.getPrototypeOf(value);
    if (proto !== Object.prototype && proto !== null) return argument();
    const keys = Reflect.ownKeys(value);
    if (keys.length > MAX_CONTEXT_NODES) return argument();
    if (keys.some((key) => typeof key !== "string")) return argument();
    const descriptors = Object.getOwnPropertyDescriptors(value);
    const copy = Object.create(null) as Record<string, unknown>;
    for (const key of keys as string[]) {
      const descriptor = descriptors[key];
      if (descriptor === undefined || !Object.hasOwn(descriptor, "value")) return argument();
      copy[key] = descriptor.value;
    }
    return copy;
  } catch { return argument(); }
}

/** Copy only bounded JSON-like data, without invoking caller getters or array methods. */
function snapshotContext(input: unknown): unknown {
  const active = new WeakSet<object>();
  const budget = { nodes: 0, text: 0 };
  const visit = (value: unknown, depth: number): unknown => {
    budget.nodes += 1;
    if (budget.nodes > MAX_CONTEXT_NODES || depth > 64) argument();
    if (value === null || typeof value === "boolean") return value;
    if (typeof value === "string") {
      budget.text += value.length;
      if (budget.text > MAX_CONTEXT_TEXT) argument();
      return value;
    }
    if (typeof value === "number") return Number.isFinite(value) ? value : argument();
    if (typeof value !== "object") return argument();
    try {
      if (active.has(value)) return argument();
      active.add(value);
      if (Array.isArray(value)) {
        const proto = Object.getPrototypeOf(value);
        if (proto !== Array.prototype) return argument();
        const earlyLengthDescriptor = Object.getOwnPropertyDescriptor(value, "length");
        if (earlyLengthDescriptor === undefined || !Object.hasOwn(earlyLengthDescriptor, "value")) return argument();
        const length = earlyLengthDescriptor.value;
        if (!Number.isSafeInteger(length) || length < 0 || length > MAX_CONTEXT_NODES) return argument();
        const keys = Reflect.ownKeys(value);
        if (keys.length !== length + 1) return argument();
        if (keys.some((key) => typeof key !== "string")) return argument();
        for (const key of keys as string[]) {
          budget.text += key.length;
          if (budget.text > MAX_CONTEXT_TEXT) return argument();
        }
        const descriptors = Object.getOwnPropertyDescriptors(value) as Record<string, PropertyDescriptor>;
        const lengthDescriptor = descriptors["length"];
        if (lengthDescriptor === undefined || !Object.hasOwn(lengthDescriptor, "value")) return argument();
        const copy: unknown[] = [];
        for (let index = 0; index < length; index += 1) {
          const key = String(index);
          const descriptor = descriptors[key];
          if (descriptor === undefined || !Object.hasOwn(descriptor, "value")) return argument();
          copy.push(visit(descriptor.value, depth + 1));
        }
        return Object.freeze(copy);
      }
      const proto = Object.getPrototypeOf(value);
      if (proto !== Object.prototype && proto !== null) return argument();
      const keys = Reflect.ownKeys(value);
      if (keys.length > MAX_CONTEXT_NODES) return argument();
      if (keys.some((key) => typeof key !== "string")) return argument();
      for (const key of keys as string[]) {
        budget.text += key.length;
        if (budget.text > MAX_CONTEXT_TEXT) return argument();
      }
      const descriptors = Object.getOwnPropertyDescriptors(value) as Record<string, PropertyDescriptor>;
      const copy = Object.create(null) as Record<string, unknown>;
      for (const key of keys as string[]) {
        const descriptor = descriptors[key];
        if (descriptor === undefined || !Object.hasOwn(descriptor, "value")) return argument();
        copy[key] = visit(descriptor.value, depth + 1);
      }
      return Object.freeze(copy);
    } catch { return argument(); }
    finally {
      if (typeof value === "object" && value !== null) active.delete(value);
    }
  };
  return visit(input, 0);
}
function lineSyntax(): never { return invalid("syntax"); }

/** Take a bounded snapshot using typed-array intrinsics, not overridable instance accessors. */
function snapshotBytes(input: unknown): Uint8Array {
  if (typeof input !== "object" || input === null) return argument();
  let tag: string | undefined;
  let length: number;
  let buffer: ArrayBuffer;
  let offset: number;
  try {
    const typedArrayPrototype = Object.getPrototypeOf(Uint8Array.prototype) as object;
    const tagGetter = Object.getOwnPropertyDescriptor(typedArrayPrototype, Symbol.toStringTag)?.get;
    const lengthGetter = Object.getOwnPropertyDescriptor(typedArrayPrototype, "byteLength")?.get;
    const bufferGetter = Object.getOwnPropertyDescriptor(typedArrayPrototype, "buffer")?.get;
    const offsetGetter = Object.getOwnPropertyDescriptor(typedArrayPrototype, "byteOffset")?.get;
    if (tagGetter === undefined || lengthGetter === undefined || bufferGetter === undefined || offsetGetter === undefined) return argument();
    tag = tagGetter.call(input) as string | undefined;
    length = lengthGetter.call(input) as number;
    buffer = bufferGetter.call(input) as ArrayBuffer;
    offset = offsetGetter.call(input) as number;
  } catch { return argument(); }
  if (tag !== "Uint8Array") return argument();
  if (length > MAX_BINDING_BYTES) invalid("too-large");
  try {
    const abProto = ArrayBuffer.prototype;
    const abLengthGetter = Object.getOwnPropertyDescriptor(abProto, "byteLength")?.get;
    const resizableGetter = Object.getOwnPropertyDescriptor(abProto, "resizable")?.get;
    if (abLengthGetter === undefined || (abLengthGetter.call(buffer) as number) < offset + length) return argument();
    if (resizableGetter !== undefined && resizableGetter.call(buffer) === true) return argument();
    // DataView throws for detached buffers, including zero-length views.
    new DataView(buffer, offset, length);
  } catch { return argument(); }
  const copy = new Uint8Array(length);
  const typed = input as Uint8Array;
  for (let i = 0; i < length; i += 1) copy[i] = typed[i] as number;
  return copy;
}

function optionTokens(line: string, directive: "type" | "op"): BindingLine {
  const parts = line.split(" ");
  if (parts.length < 2 || !HOST_NAME.test(parts[1] as string)) lineSyntax();
  const options = new Map<string, string>();
  for (const token of parts.slice(2)) {
    const eq = token.indexOf("=");
    if (eq <= 0 || eq === token.length - 1) lineSyntax();
    const key = token.slice(0, eq);
    if (options.has(key) || !(directive === "type" ? TYPE_KEYS : OP_KEYS).has(key)) invalid(directive === "type" ? "type-shape" : "op-key");
    options.set(key, token.slice(eq + 1));
  }
  return { directive, args: [parts[1] as string], options };
}

/** Parse the bounded byte and line phases; returned handles contain no reachable syntax state. */
export function parseV2Binding(input: Uint8Array): ParsedV2Binding {
  const bytes = snapshotBytes(input);
  let text: string;
  try { text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes); }
  catch { return invalid("invalid-utf8"); }
  if (text.startsWith("\uFEFF")) invalid("bom");
  if (text.includes("\r")) invalid("cr");
  for (const ch of text) {
    const cp = ch.codePointAt(0) as number;
    if ((cp < 0x20 && ch !== "\n") || cp === 0x7f) invalid("control-character");
  }
  const single = new Map<string, string>();
  const values: string[] = [];
  const types: BindingLine[] = [];
  const ops: BindingLine[] = [];
  const seenMulti = new Set<string>();
  for (const line of text.split("\n")) {
    if (line === "" || line.startsWith("#")) continue;
    if (!/^[\x21-\x7e]+(?: [\x21-\x7e]+)*$/.test(line)) lineSyntax();
    const firstSpace = line.indexOf(" ");
    const directive = firstSpace < 0 ? line : line.slice(0, firstSpace);
    const argsText = firstSpace < 0 ? "" : line.slice(firstSpace + 1);
    if (ONE_LINE_DIRECTIVES.has(directive)) {
      const args = argsText === "" ? [] : argsText.split(" ");
      if (args.length !== 1) lineSyntax();
      if (directive === "levels" && (args[0] as string).split(",").some((level) => level === "")) lineSyntax();
      if (single.has(directive)) invalid("duplicate-directive");
      const value = args[0] as string;
      if (directive === "lane" && !LANE.test(value)) invalid("bad-value");
      if (directive === "package") {
        const slash = value.indexOf("/");
        if (slash <= 0 || slash !== value.lastIndexOf("/") || !LANE.test(value.slice(0, slash)) || !PACKAGE.test(value.slice(slash + 1))) invalid("bad-value");
      }
      if (directive === "module" && !MODULE.test(value)) invalid("bad-value");
      if (directive === "source" && (value.startsWith("/") || value.includes("\\") || value.includes(":") || value.split("/").some((part) => part === "" || part === "..") || !value.split("/").every((part) => SOURCE_PART.test(part)))) invalid("bad-value");
      if (directive === "seed") parseSeed(value);
      if (directive === "depth" && value !== "full" && value !== "slim") invalid("bad-value");
      if (directive === "levels" && new Set(value.split(",")).size !== value.split(",").length) invalid("bad-value");
      single.set(directive, value);
    } else if (directive === "values") {
      const args = argsText === "" ? [] : argsText.split(" ");
      if (args.length === 0 || args.some((item) => !/^[^=]*=.+$/.test(item))) lineSyntax();
      if (seenMulti.has(directive)) invalid("duplicate-directive");
      seenMulti.add(directive);
      values.push(...args);
    } else if (directive === "type" || directive === "op") {
      const parsed = optionTokens(line, directive);
      const list = directive === "type" ? types : ops;
      if (list.some((item) => item.args[0] === parsed.args[0])) invalid("duplicate-directive");
      list.push(parsed);
    } else {
      invalid("unknown-directive");
    }
  }
  const handle = Object.freeze(Object.create(null)) as ParsedV2Binding;
  parsedStates.set(handle as object, Object.freeze({
    single: new Map(single), values: Object.freeze([...values]),
    types: Object.freeze(types.map((x) => Object.freeze({ ...x, args: Object.freeze([...x.args]), options: x.options === undefined ? undefined : new Map(x.options) }))),
    ops: Object.freeze(ops.map((x) => Object.freeze({ ...x, args: Object.freeze([...x.args]), options: x.options === undefined ? undefined : new Map(x.options) }))),
  }));
  return handle;
}

function sortedObject<T>(rows: Iterable<readonly [string, T]>): Record<string, T> {
  const result = Object.create(null) as Record<string, T>;
  for (const [key, value] of rows) result[key] = value;
  return result;
}
function assertUniqueNames(input: unknown): input is readonly string[] {
  if (!Array.isArray(input)) return false;
  const names: string[] = [];
  for (let index = 0; index < input.length; index += 1) {
    const name = input[index];
    if (typeof name !== "string" || name.length === 0) return false;
    names.push(name);
  }
  return new Set(names).size === names.length;
}
function isValidatedHost(value: unknown): value is V2BindingHost {
  return typeof value === "object" && value !== null && validatedHosts.has(value);
}

/** Validate an untrusted host description once and return its immutable projection. */
export function readV2BindingHost(raw: unknown): V2BindingHost {
  if (isValidatedHost(raw)) return raw;
  const host = readHost(snapshotContext(raw));
  validatedHosts.add(host);
  return host;
}

function readHost(raw: unknown): V2BindingHost {
  const host = ownRecord(raw);
  const expected = ["values", "exports", "discriminators", "immutable"];
  if (Object.keys(host).length !== expected.length || expected.some((key) => !Object.hasOwn(host, key))) argument();
  const valuesRaw = ownRecord(host["values"]);
  const values: Record<string, readonly string[]> = Object.create(null) as Record<string, readonly string[]>;
  for (const key of Object.keys(valuesRaw)) {
    const names = valuesRaw[key];
    if (!VALUE_NAMES.has(key) || !assertUniqueNames(names)) argument();
    values[key] = Object.freeze([...names]);
  }
  const exports = host["exports"];
  const discriminators = host["discriminators"];
  const immutable = host["immutable"];
  if (!assertUniqueNames(exports) || !assertUniqueNames(discriminators) || !assertUniqueNames(immutable)) argument();
  return Object.freeze({
    values: Object.freeze(values),
    exports: Object.freeze([...exports]),
    discriminators: Object.freeze([...discriminators]),
    immutable: Object.freeze([...immutable]),
  });
}

function corpusViews(raw: V2BindingCorpus): { table: TypeTable; ops: Map<string, OpSig> } {
  const corpus = ownRecord(raw);
  if (Object.keys(corpus).length !== 2 || !Object.hasOwn(corpus, "types") || !Object.hasOwn(corpus, "ops")) argument();
  const rawTypes = ownRecord(corpus["types"]);
  const rawOps = ownRecord(corpus["ops"]);
  let table: TypeTable;
  try { table = readTypeTable(rawTypes, "corpus"); }
  catch (error) { if (error instanceof KitError) argument(); throw error; }
  const ops = new Map<string, OpSig>();
  for (const [name, row] of Object.entries(rawOps)) {
    if (!isName(name)) argument();
    try {
      const op = readOp(name, row);
      const opMeta = ownRecord(row);
      const inout = opMeta["inout"];
      const fresh = opMeta["fresh"];
      if (inout !== undefined) {
        if (!Array.isArray(inout)) argument();
        let previous = -1;
        for (let index = 0; index < inout.length; index += 1) {
          const name = inout[index];
          if (typeof name !== "string") argument();
          const parameterIndex = op.params.findIndex((param) => param.name === name);
          if (parameterIndex <= previous) argument();
          previous = parameterIndex;
        }
      }
      if (fresh !== undefined && typeof fresh !== "boolean") argument();
      if (fresh === true && Array.isArray(inout) && inout.length > 0) argument();
      rawOpMetadata.set(op, { inout: (inout as string[] | undefined) ?? [], fresh: fresh === true });
      ops.set(name, op);
    }
    catch (error) { if (error instanceof KitError) argument(); throw error; }
  }
  const checkKnownType = (ty: Ty): void => {
    if (ty.k === "Name") {
      if (!table.data.has(ty.name)) argument();
    } else if (ty.k === "Result") {
      if (ty.ok !== null) checkKnownType(ty.ok);
      if (ty.err === null || !table.errors.has(ty.err)) argument();
    } else if (ty.k === "Tuple") ty.of.forEach(checkKnownType);
    else if (ty.k === "List" || ty.k === "Option") if (ty.of !== null) checkKnownType(ty.of);
  };
  for (const op of ops.values()) {
    for (const param of op.params) checkKnownType(param.ty);
    checkKnownType(op.ret);
  }
  return { table, ops };
}

/** Internal kit preflight: malformed corpus/host data is a harness failure before byte outcomes. */
export function prepareV2BindingContext(rawCorpus: V2BindingCorpus, rawHost: unknown): void {
  readV2BindingHost(rawHost);
  corpusViews(snapshotContext(rawCorpus) as V2BindingCorpus);
}
function directValueName(ty: Ty): string | undefined {
  switch (ty.k) {
    case "Bool": return "Bool";
    case "U": return `U${ty.w}`;
    case "I": return `I${ty.w}`;
    case "Nat": return "Nat";
    case "Bytes": return "Bytes";
    case "Tuple": return "Tuple";
    case "List": return "List";
    case "Option": return "Option";
    case "Result": return undefined;
    case "Name": return undefined;
    case "Int": return undefined;
  }
}
function isResult(ty: Ty): ty is Extract<Ty, { k: "Result" }> { return ty.k === "Result"; }
function effectiveResult(ty: Ty): Ty {
  if (ty.k === "Result" && ty.ok !== null) return ty.ok;
  return ty;
}
function typeDecl(table: TypeTable, name: string): "record" | "variant" | undefined { return table.data.get(name); }
function collectTypeClosure(name: string, table: TypeTable, out: Set<string>, values: Set<string>, seen = new Set<string>()): void {
  if (seen.has(name)) return;
  seen.add(name);
  const kind = table.data.get(name);
  if (kind === undefined) return;
  out.add(name);
  const memberTypes = kind === "record"
    ? (table.records.get(name) ?? []).map((row) => row.type)
    : (table.variants.get(name) ?? []).flatMap((ctor) => [...ctor.payload]);
  for (const text of memberTypes) collectTy(parseType(text, { allowNamedWidth: true }), table, out, values, seen);
}
function collectTy(ty: Ty, table: TypeTable, types: Set<string>, values: Set<string>, seen = new Set<string>()): void {
  if (ty.k === "Name") { collectTypeClosure(ty.name, table, types, values, seen); return; }
  if (ty.k === "Result") { if (ty.ok !== null) collectTy(ty.ok, table, types, values, seen); return; }
  const name = directValueName(ty);
  if (name !== undefined) values.add(name);
  if (ty.k === "Tuple") ty.of.forEach((x) => collectTy(x, table, types, values, seen));
  if (ty.k === "List" || ty.k === "Option") if (ty.of !== null) collectTy(ty.of, table, types, values, seen);
}
function levelReason(levels: string[]): void {
  for (const level of levels) if (!LEVELS.has(level)) invalid("level-unknown");
  const set = new Set(levels);
  if ((set.has("ir.fixed") || set.has("ir.tuple") || set.has("ir.seq") || set.has("ir.inout.records")) && !set.has("ir.core")) invalid("level-implication");
  if (set.has("ir.data") && !set.has("ir.tuple")) invalid("level-implication");
  if (set.has("ir.list") && !set.has("ir.data")) invalid("level-implication");
}
function parseSeed(raw: string): bigint {
  const hex = raw.startsWith("0x");
  const digits = hex ? raw.slice(2) : raw;
  const pattern = hex ? /^[0-9a-fA-F]+(?:_[0-9a-fA-F]+)*$/ : /^[0-9]+(?:_[0-9]+)*$/;
  if (!pattern.test(digits)) invalid("bad-value");
  const compact = digits.replaceAll("_", "").replace(/^0+/, "") || "0";
  if (compact.length > (hex ? 16 : 20)) invalid("bad-value");
  const value = BigInt(`${hex ? "0x" : ""}${compact}`);
  if (value >= (1n << 64n)) invalid("bad-value");
  return value;
}
function typeBindingLine(line: BindingLine, table: TypeTable, host: V2BindingHost): { name: string; normalized: { host: string; fields?: string[]; ctors?: string[] } } {
  const name = line.args[0] as string;
  const kind = typeDecl(table, name);
  if (kind === undefined) invalid("type-unknown");
  const opts = line.options as Map<string, string>;
  const hostName = opts.get("host");
  const fields = opts.get("fields");
  const ctors = opts.get("ctors");
  if (hostName === undefined || (fields === undefined) === (ctors === undefined)) invalid("type-shape");
  if (!host.exports.includes(hostName)) invalid("export-unknown");
  if (kind === "record") {
    const rawFields = (table.records.get(name) ?? []).map((field) => field.name);
    if (ctors !== undefined || fields === undefined) invalid("type-shape");
    const hostFields = fields.split(",");
    if (hostFields.length !== rawFields.length || hostFields.some((f) => !HOST_NAME.test(f)) || new Set(hostFields).size !== hostFields.length) invalid("type-shape");
    return { name, normalized: { host: hostName, fields: hostFields } };
  }
  const corpusCtors = (table.variants.get(name) ?? []).map((ctor) => ctor.name);
  if (fields !== undefined || ctors === undefined) invalid("type-shape");
  const hostCtors = ctors.split(",");
  if (hostCtors.some((x) => !HOST_NAME.test(x)) || new Set(hostCtors).size !== hostCtors.length || hostCtors.length !== corpusCtors.length || hostCtors.some((x) => !corpusCtors.includes(x))) invalid("type-shape");
  return { name, normalized: { host: hostName, ctors: corpusCtors } };
}
function mappingFor(ty: Ty, values: ReadonlyMap<string, string>, typeMap: ReadonlyMap<string, { host: string }>): string | undefined {
  if (ty.k === "Name") return typeMap.get(ty.name)?.host;
  const name = directValueName(ty);
  if (name === undefined) return undefined;
  return values.get(name);
}
function representationAllowed(ty: Ty, representation: string, host: V2BindingHost, typeMap: ReadonlyMap<string, { host: string }>): boolean {
  if (ty.k === "Name") return typeMap.get(ty.name)?.host === representation;
  const name = directValueName(ty);
  return name !== undefined && host.values[name]?.includes(representation) === true;
}
function parseValueLines(parts: readonly string[], host: V2BindingHost): Map<string, string> {
  const values = new Map<string, string>();
  for (const token of parts) {
    const eq = token.indexOf("=");
    if (eq <= 0 || eq === token.length - 1) lineSyntax();
    const name = token.slice(0, eq);
    const repr = token.slice(eq + 1);
    if (!VALUE_NAMES.has(name) || values.has(name)) invalid("values-name");
    const allowed = host.values[name];
    if (allowed === undefined || !allowed.includes(repr)) invalid("values-representation");
    values.set(name, repr);
  }
  return values;
}
function parseCommaList(raw: string, reason: BindingReason): string[] {
  const parts = raw.split(",");
  if (parts.some((x) => x === "")) invalid(reason);
  return parts;
}
function useClosure(ops: Map<string, OpSig>, table: TypeTable): { neededTypes: Set<string>; neededValues: Set<string> } {
  const neededTypes = new Set<string>();
  const neededValues = new Set<string>();
  for (const op of ops.values()) {
    for (const param of op.params) collectTy(param.ty, table, neededTypes, neededValues);
    collectTy(effectiveResult(op.ret), table, neededTypes, neededValues);
  }
  return { neededTypes, neededValues };
}
function validateResultBinding(
  line: BindingLine,
  op: OpSig,
  table: TypeTable,
  host: V2BindingHost,
  values: Map<string, string>,
  typeBindings: Map<string, { host: string }>,
): Record<string, unknown> {
  const opts = line.options as Map<string, string>;
  const exportName = opts.get("export");
  if (exportName === undefined) invalid("export-missing");
  if (!host.exports.includes(exportName)) invalid("export-unknown");
  const normalized: Record<string, unknown> = { export: exportName };
  const argsRaw = opts.get("args");
  if (argsRaw !== undefined) {
    const args = parseCommaList(argsRaw, "args");
    if (args.length !== op.params.length) invalid("args");
    for (let i = 0; i < args.length; i += 1) {
      if (!representationAllowed(op.params[i]!.ty, args[i] as string, host, typeBindings)) invalid("args");
    }
    normalized["args"] = args;
  }
  const retRaw = opts.get("ret");
  const resultType = effectiveResult(op.ret);
  if (retRaw !== undefined) {
    if (!representationAllowed(resultType, retRaw, host, typeBindings)) invalid("ret");
    normalized["ret"] = retRaw;
  }
  const width = opts.get("width");
  if ((op.widthParams.length > 0 && width === undefined) || (op.widthParams.length === 0 && width !== undefined) || (width !== undefined && width !== "implicit" && width !== "runtime")) invalid("width");
  if (width !== undefined) normalized["width"] = width;

  const errorKeys = ["errors", "error", "err_any"].filter((key) => opts.has(key));
  if (errorKeys.length > 1) invalid("errors-form");
  if (isResult(op.ret)) {
    if (errorKeys.length === 0) invalid("errors-missing");
  } else if (errorKeys.length > 0) invalid("errors-unexpected");
  if (errorKeys.length > 0) {
    if (!isResult(op.ret) || op.ret.err === null) invalid("errors-form");
    const cases = table.errors.get(op.ret.err);
    if (cases === undefined) invalid("errors-case");
    const key = errorKeys[0] as string;
    const raw = opts.get(key) as string;
    if (key === "errors") {
      const rows = parseCommaList(raw, "errors-case");
      const mapped = new Map<string, string>();
      const discriminators = new Set<string>();
      for (const row of rows) {
        const colon = row.indexOf(":");
        if (colon <= 0 || colon === row.length - 1) invalid("errors-case");
        const caseName = row.slice(0, colon);
        const discriminator = row.slice(colon + 1);
        if (!cases.includes(caseName) || mapped.has(caseName)) invalid("errors-case");
        if (discriminator === "panics") invalid("panics-form");
        if (BARE_DISCRIMINATORS.has(discriminator)) invalid("discriminator-bare");
        if (!host.discriminators.includes(discriminator)) invalid("discriminator-unknown");
        if (discriminators.has(discriminator)) invalid("discriminator-shared");
        mapped.set(caseName, discriminator);
        discriminators.add(discriminator);
      }
      if (mapped.size !== cases.length) invalid("errors-incomplete");
      normalized["errors"] = sortedObject(mapped);
    } else {
      const caseName = raw;
      if (!cases.includes(caseName)) invalid("errors-case");
      if (key === "err_any") {
        if (cases.length > 1) invalid("err-any-multi");
        normalized["err_any"] = caseName;
      } else {
        if (cases.length > 1) invalid("panics-form");
        if (!host.discriminators.includes("panics")) invalid("discriminator-unknown");
        normalized["error"] = caseName;
      }
    }
  }
  const inoutRaw = opts.get("inout");
  const declaredInout = (readRawInout(op.name, table, op, line) as readonly string[]);
  if (declaredInout.length > 0 && inoutRaw === undefined) invalid("inout-param");
  if (inoutRaw !== undefined) {
    const pairs = parseCommaList(inoutRaw, "inout-param");
    const mapped = new Map<string, string>();
    for (const pair of pairs) {
      const colon = pair.indexOf(":");
      if (colon <= 0 || colon === pair.length - 1) invalid("inout-param");
      const param = pair.slice(0, colon);
      const form = pair.slice(colon + 1);
      if (!declaredInout.includes(param) || mapped.has(param)) invalid("inout-param");
      const signature = op.params.find((p) => p.name === param);
      if (signature === undefined) invalid("inout-param");
      if (!new Set(["mutable", "growable", "cell", "returned"]).has(form)) invalid("inout-form");
      const bytes = signature.ty.k === "Bytes";
      const cell = signature.ty.k === "Bool" || signature.ty.k === "Nat" || signature.ty.k === "U" || signature.ty.k === "I";
      if (((form === "mutable" || form === "growable") && !bytes) || (form === "cell" && !cell)) invalid("inout-form");
      mapped.set(param, form);
    }
    if (mapped.size !== declaredInout.length) invalid("inout-param");
    normalized["inout"] = sortedObject(mapped);
  }
  const freshRaw = opts.get("fresh");
  const corpusFresh = readRawFresh(table, op.name, op);
  if (freshRaw !== undefined && !corpusFresh) invalid("fresh");
  if (freshRaw !== undefined && freshRaw !== "probe" && freshRaw !== "immutable") invalid("fresh");
  if (corpusFresh) {
    const fresh = freshRaw ?? "probe";
    if (fresh === "immutable" && !isImmutableResult(resultType, retRaw ?? mappingFor(resultType, values, typeBindings), host, values, typeBindings)) invalid("fresh");
    normalized["fresh"] = fresh;
  }
  return normalized;
}

// `inout` and `fresh` are read from corpus metadata stored during row parsing.
const rawOpMetadata = new WeakMap<OpSig, { inout: readonly string[]; fresh: boolean }>();
function readRawInout(_name: string, _table: TypeTable, op: OpSig, _line: BindingLine): readonly string[] { return rawOpMetadata.get(op)?.inout ?? []; }
function readRawFresh(_table: TypeTable, _name: string, op: OpSig): boolean { return rawOpMetadata.get(op)?.fresh ?? false; }
function isImmutableResult(
  ty: Ty, override: string | undefined, host: V2BindingHost,
  values: Map<string, string>, typeBindings: Map<string, { host: string }>,
): boolean {
  if (ty.k === "Name") {
    const hostName = override ?? typeBindings.get(ty.name)?.host;
    return hostName !== undefined && host.immutable.includes(hostName);
  }
  if (ty.k === "Tuple" || ty.k === "List" || ty.k === "Option") {
    const key = ty.k;
    const repr = override ?? values.get(key);
    if (repr === undefined || !host.immutable.includes(repr)) return false;
    if (ty.k === "Tuple") return ty.of.every((x) => isImmutableResult(x, undefined, host, values, typeBindings));
    return ty.of === null || isImmutableResult(ty.of, undefined, host, values, typeBindings);
  }
  const valueName = directValueName(ty);
  if (valueName === undefined) return false;
  const repr = override ?? values.get(valueName);
  return repr !== undefined && host.immutable.includes(repr);
}

/** Validate the whole binding against its corpus declarations and closed host lists. */
export function validateV2Binding(parsed: ParsedV2Binding, rawCorpus: V2BindingCorpus, rawHost: unknown): NormalizedV2Binding {
  if (typeof parsed !== "object" || parsed === null || !parsedStates.has(parsed as object)) argument();
  const state = parsedStates.get(parsed as object);
  if (state === undefined) argument();
  const host = readV2BindingHost(rawHost);
  const { table, ops } = corpusViews(snapshotContext(rawCorpus) as V2BindingCorpus);
  const required = ["lane", "package", "module", "import", "source", "seed", "depth", "levels"];
  if (required.some((key) => !state.single.has(key))) invalid("missing-directive");
  const lane = state.single.get("lane") as string;
  const packageName = state.single.get("package") as string;
  const module = state.single.get("module") as string;
  const importName = state.single.get("import") as string;
  const source = state.single.get("source") as string;
  const depth = state.single.get("depth") as string;
  const seed = parseSeed(state.single.get("seed") as string);
  const levels = parseCommaList(state.single.get("levels") as string, "syntax");
  if (new Set(levels).size !== levels.length) invalid("bad-value");
  levelReason(levels);
  const packageSlash = packageName.indexOf("/");
  if (!LANE.test(lane) || packageSlash < 0 || packageName.slice(0, packageSlash) !== lane || !PACKAGE.test(packageName.slice(packageSlash + 1))) invalid("bad-value");
  if (!MODULE.test(module) || importName.length === 0 || source.startsWith("/") || source.includes("\\") || source.includes(":" ) || source.split("/").some((part) => part === "" || part === "..") || !source.split("/").every((part) => SOURCE_PART.test(part))) invalid("bad-value");
  if (depth !== "full" && depth !== "slim") invalid("bad-value");

  const values = parseValueLines(state.values, host);
  const typeLines = new Map<string, { host: string; fields?: string[]; ctors?: string[] }>();
  for (const line of state.types) {
    const parsedType = typeBindingLine(line, table, host);
    typeLines.set(parsedType.name, parsedType.normalized);
  }
  const { neededTypes, neededValues } = useClosure(ops, table);
  for (const typeName of neededTypes) if (!typeLines.has(typeName)) invalid("type-missing");
  for (const valueName of neededValues) if (!values.has(valueName)) invalid("values-missing");

  for (const line of state.ops) if (!ops.has(line.args[0] as string)) invalid("op-unknown");
  for (const name of ops.keys()) if (!state.ops.some((line) => line.args[0] === name)) invalid("op-missing");
  const normalizedOps = new Map<string, Record<string, unknown>>();
  // Preserve corpus op insertion order for diagnostics, while object equality is order independent.
  for (const [name, op] of ops) {
    const line = state.ops.find((row) => row.args[0] === name);
    if (line === undefined) invalid("op-missing");
    normalizedOps.set(name, validateResultBinding(line, op, table, host, values, typeLines));
  }
  const normalizedValues = sortedObject(values);
  const normalizedTypes = sortedObject(typeLines);
  const normalized = {
    lane, package: packageName, module, import: importName, source,
    depth: depth as "full" | "slim", seed: seed.toString(10),
    levels: [...levels].sort(), values: normalizedValues, types: normalizedTypes,
    ops: sortedObject(normalizedOps),
  };
  return normalized;
}

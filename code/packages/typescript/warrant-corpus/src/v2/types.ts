/**
 * # Types: the section 2.1 grammar, the section 2.2 table, and the type relations
 *
 * One grammar names a type everywhere a type is named: ops, binders, stream
 * contexts, manifests, bindings and the model IR.
 *
 *     type = "Bool" | "U8" | "U16" | "U32" | "U64" | "I8" | "I16" | "I32" | "I64"
 *          | "Nat" | "Bytes" | "Bytes<" N ">" | "(" type { "," type } ")"
 *          | "List<" type ">" | "Option<" type ">" | "Result<" type "," ErrName ">"
 *          | Name
 *
 * `Int` is the mathematical integer.  It exists *inside the IR only*, as the
 * type of an intermediate (`Nat - Nat`) and of a `lit` node, so the parser only
 * accepts it when the caller says it may.
 *
 * A runner reads the type syntax of **every** defined level, implemented or
 * not ([D64], R69): a tuple type, a record or `Option` name, and a `List<T>`
 * parse here, and {@link typeLevels} says which level each one needs.  What
 * this lane cannot *run* it can still *name*.
 *
 * ## The static type of an IR expression
 *
 * The IR carries no types, so the checker infers one per node.  Besides the
 * declared types it needs three "unfinished" shapes (section 16.15 R41):
 *
 *   * a bare `ok(e)` has an *undetermined error type*: `Result<T, ?>`;
 *   * a bare `err("CASE")` has an *undetermined payload*: `Result<?, E>`, with
 *     `E` one of the error types that declare `CASE`;
 *   * and a bytes literal is `Bytes<len>`: **a width is part of the type**
 *     (R51), so that `Bytes<2>` flows to `Bytes` and to nothing else.
 *
 * Two relations decide what fits where (R51): `flows(s, t)` ("a value of `s`
 * may be used where `t` is wanted") and `unify(a, b)` ("the common type", used
 * for the branches of an `if` and the operands of `eq`).
 */

import { KitError, type KitCode } from "./errors.ts";

/** Fixed-width integer widths. */
export type Width = 8 | 16 | 32 | 64;

/** A Warrant type, as the checker sees it. */
export type Ty =
  | { readonly k: "Bool" }
  | { readonly k: "Int" }
  | { readonly k: "Nat" }
  | { readonly k: "U"; readonly w: Width }
  | { readonly k: "I"; readonly w: Width }
  /** `n` is a literal width, a named static width (`Bytes<N>` in an op), or `null` for plain `Bytes`. */
  | { readonly k: "Bytes"; readonly n: number | string | null }
  | { readonly k: "Tuple"; readonly of: readonly Ty[] }
  | { readonly k: "List"; readonly of: Ty }
  | { readonly k: "Option"; readonly of: Ty | null }
  /**
   * `ok === null` is an undetermined payload (bare `err`), `err === null` an
   * undetermined error type (bare `ok`, or a bare `err` whose case more than one
   * error type declares, in which case `cands` lists them).
   */
  | { readonly k: "Result"; readonly ok: Ty | null; readonly err: string | null; readonly cands?: readonly string[] }
  /** A record or variant declared in `types` (level `ir.data`). */
  | { readonly k: "Name"; readonly name: string };

export const BOOL: Ty = Object.freeze({ k: "Bool" as const });
export const INT: Ty = Object.freeze({ k: "Int" as const });
export const NAT: Ty = Object.freeze({ k: "Nat" as const });
export const BYTES: Ty = Object.freeze({ k: "Bytes" as const, n: null });

/**
 * The scalar type names.  A `Map`, never a plain object: a name read from input
 * (`constructor`, `toString`, `__proto__`...) must not find a member inherited
 * from `Object.prototype` (section 2.2 rule 4).
 */
const SCALARS: ReadonlyMap<string, Ty> = new Map<string, Ty>([
  ["Bool", BOOL],
  ["Nat", NAT],
  ["Int", INT],
  ["U8", { k: "U", w: 8 }],
  ["U16", { k: "U", w: 16 }],
  ["U32", { k: "U", w: 32 }],
  ["U64", { k: "U", w: 64 }],
  ["I8", { k: "I", w: 8 }],
  ["I16", { k: "I", w: 16 }],
  ["I32", { k: "I", w: 32 }],
  ["I64", { k: "I", w: 64 }],
]);

/** The largest `Bytes<N>` width and the largest `Bytes` value in a corpus (VER04h section 3). */
export const MAX_WIDTH = 4096;
/** Type depth: the number of constructors enclosing a name (section 2.2 rule 1, R40). */
export const MAX_TYPE_DEPTH = 16;

const NAME = /^[A-Za-z_][A-Za-z0-9_]*$/;
const DECIMAL = /^(?:0|[1-9][0-9]*)$/;

/** Is `text` a name in the section 2.2 grammar (`[A-Za-z_][A-Za-z0-9_]*`)? */
export function isName(text: string): boolean {
  return NAME.test(text);
}

/** Options of {@link parseType}. */
export interface ParseOptions {
  /** Accept `Int` (only a `lit` node's `type` field may write it). */
  readonly allowInt?: boolean;
  /** Accept a named static width, `Bytes<N>` with `N` a name (an op signature only). */
  readonly allowNamedWidth?: boolean;
  /** The deepest wrapper nesting accepted (default 16; the domain checker is lenient, see there). */
  readonly maxDepth?: number;
  /** The code a refusal carries (default `type`). */
  readonly code?: KitCode;
}

/**
 * Parse type text.  A hostile string cannot make this recurse deeply: it stops
 * at `maxDepth` wrappers, so recursion is bounded by 17 frames at the default.
 */
export function parseType(text: string, options: ParseOptions = {}): Ty {
  const code = options.code ?? "type";
  const maxDepth = options.maxDepth ?? MAX_TYPE_DEPTH;
  let at = 0;
  const fail = (why: string): never => {
    throw new KitError(code, `type text refused: ${why}`);
  };
  const identifier = (): string => {
    const start = at;
    while (at < text.length && /[A-Za-z0-9_]/.test(text.charAt(at))) at += 1;
    return text.slice(start, at);
  };
  const expect = (char: string): void => {
    if (text.charAt(at) !== char) fail(`expected ${char}`);
    at += 1;
  };

  const parse = (depth: number): Ty => {
    if (depth > maxDepth) fail("nested deeper than 16 constructors");
    if (text.charAt(at) === "(") {
      at += 1;
      const of: Ty[] = [parse(depth + 1)];
      while (text.charAt(at) === ",") {
        at += 1;
        of.push(parse(depth + 1));
        if (of.length > 8) fail("tuple wider than 8 components");
      }
      expect(")");
      if (of.length < 2) fail("tuple with fewer than 2 components");
      return { k: "Tuple", of };
    }
    const word = identifier();
    if (word === "") return fail("a type was expected");
    if (word === "Bytes") {
      if (text.charAt(at) !== "<") return { k: "Bytes", n: null };
      at += 1;
      const close = text.indexOf(">", at);
      if (close < 0) return fail("unclosed Bytes<");
      const inside = text.slice(at, close);
      at = close + 1;
      if (DECIMAL.test(inside)) {
        const width = Number(inside);
        if (inside.length > 4 || width > MAX_WIDTH) return fail("width over 4096");
        return { k: "Bytes", n: width };
      }
      if (options.allowNamedWidth === true && NAME.test(inside)) return { k: "Bytes", n: inside };
      return fail("not a decimal width");
    }
    if (word === "List" || word === "Option") {
      expect("<");
      const inner = parse(depth + 1);
      expect(">");
      return word === "List" ? { k: "List", of: inner } : { k: "Option", of: inner };
    }
    if (word === "Result") {
      expect("<");
      const ok = parse(depth + 1);
      expect(",");
      const err = identifier();
      if (err === "" || !NAME.test(err)) return fail("an error type name was expected");
      expect(">");
      return { k: "Result", ok, err };
    }
    if (word === "Int" && options.allowInt !== true) return fail("Int is IR-internal");
    const scalar = SCALARS.get(word);
    // An OpSig is publicly reachable from Program. Never let its mutable Ty
    // leaf share the singleton template used by later parseType/readOp calls.
    if (scalar !== undefined) return { ...scalar };
    return { k: "Name", name: word };
  };

  const result = parse(0);
  if (at !== text.length) fail("trailing text");
  return result;
}

// ---------------------------------------------------------------------------
// The `types` table (section 2.2)
// ---------------------------------------------------------------------------

/**
 * The part of the `types` table this lane needs: which names are error types
 * (and their cases, in declaration order) and which are records or variants
 * (their *level* is all this lane can say about them).
 */
export interface TypeTable {
  readonly errors: ReadonlyMap<string, readonly string[]>;
  readonly data: ReadonlyMap<string, "record" | "variant">;
  /** Ordered field names and type texts for every record, preserved for the S7b binding validator. */
  readonly records: ReadonlyMap<string, readonly RecordField[]>;
  /** Ordered constructors and payload type texts for every variant. */
  readonly variants: ReadonlyMap<string, readonly VariantCtor[]>;
}

export interface RecordField {
  readonly name: string;
  readonly type: string;
}

export interface VariantCtor {
  readonly name: string;
  readonly payload: readonly string[];
}

/** A runtime immutable map: unlike `Object.freeze(new Map())`, there is no mutator method or exposed backing map. */
class ImmutableMap<K, V> implements ReadonlyMap<K, V> {
  readonly #inner: Map<K, V>;

  constructor(source: Iterable<readonly [K, V]>) {
    this.#inner = new Map(source);
    Object.freeze(this);
  }

  get size(): number { return this.#inner.size; }
  get(key: K): V | undefined { return this.#inner.get(key); }
  has(key: K): boolean { return this.#inner.has(key); }
  entries(): MapIterator<[K, V]> { return this.#inner.entries(); }
  keys(): MapIterator<K> { return this.#inner.keys(); }
  values(): MapIterator<V> { return this.#inner.values(); }
  forEach(callbackfn: (value: V, key: K, map: ReadonlyMap<K, V>) => void, thisArg?: unknown): void {
    this.#inner.forEach((value, key) => callbackfn.call(thisArg, value, key, this));
  }
  [Symbol.iterator](): MapIterator<[K, V]> { return this.#inner[Symbol.iterator](); }
  get [Symbol.toStringTag](): string { return "ImmutableMap"; }
}

function immutableMap<K, V>(source: Iterable<readonly [K, V]>): ReadonlyMap<K, V> {
  return new ImmutableMap(source);
}

export const EMPTY_TABLE: TypeTable = Object.freeze({
  errors: immutableMap<string, readonly string[]>([]),
  data: immutableMap<string, "record" | "variant">([]),
  records: immutableMap<string, readonly RecordField[]>([]),
  variants: immutableMap<string, readonly VariantCtor[]>([]),
});

/** Section 2.2 rules 3 and 4: a record field is a `[name, type]` pair, `name` in the name grammar and `type` text. */
function readField(field: unknown, code: KitCode): { name: string; type: string } {
  if (!Array.isArray(field) || field.length !== 2 || typeof field[0] !== "string" || !NAME.test(field[0]) || typeof field[1] !== "string") {
    throw new KitError(code, "a record field is [name, type] with a name in the name grammar");
  }
  return { name: field[0], type: field[1] };
}

/**
 * The member types of one record or variant, kept for the whole-table checks
 * (R108, R117): the type texts of its fields or constructor components.
 */
type Members = readonly string[];

/**
 * R108 and R117, the checks that need the whole table: read every member type
 * of a record or variant, then refuse a name the table does not declare as a
 * record or variant (which is also an error type used as a value type, R117),
 * and a record or variant that contains itself, directly or through any chain
 * of `Option`, `Result` payloads, tuples and `List` (R118: `List<Self>` is
 * recursion, because the rule is about the type and not about which values exist).
 *
 * Nothing here recurses over the table.  A hostile table can name a chain of a
 * million records, or close the chain into a ring, so the cycle test is Kahn's
 * algorithm on the "contains" graph: repeatedly remove a name that contains no
 * remaining name; if any name is left, the leftovers are the rings and the
 * names that lead into one.  Parsing a
 * member type recurses at most 17 frames (the depth limit of section 2.2 rule 1).
 */
function checkMembers(rows: ReadonlyMap<string, Members>, errors: ReadonlyMap<string, readonly string[]>, code: KitCode): void {
  const contains = new Map<string, Set<string>>();
  for (const [owner, texts] of rows) {
    const mentioned = new Set<string>();
    for (const text of texts) {
      // `Int` is IR-internal and is refused here with every other malformed text; a named width is an op signature's.
      const ty = parseType(text, { code });
      // An explicit work list: a type is a tree of at most 17 levels, but the walk has no reason to rely on it.
      const pending: Ty[] = [ty];
      while (pending.length > 0) {
        const at = pending.pop() as Ty;
        switch (at.k) {
          case "Tuple":
            pending.push(...at.of);
            break;
          case "List":
            pending.push(at.of);
            break;
          case "Option":
            if (at.of !== null) pending.push(at.of);
            break;
          case "Result":
            if (at.ok !== null) pending.push(at.ok);
            if (at.err === null || !errors.has(at.err)) throw new KitError(code, "an error type is not declared");
            break;
          case "Name":
            // A name is a record or variant of the table.  An error type is not a value type (R117) and a missing one is no type.
            if (!rows.has(at.name)) {
              throw new KitError(code, errors.has(at.name) ? "an error type is not a value type" : "a field names a type the table does not declare");
            }
            mentioned.add(at.name);
            break;
          default:
        }
      }
    }
    contains.set(owner, mentioned);
  }
  // Kahn's algorithm over the reverse edges: a name leaves the graph once every name it contains has left.
  const waiting = new Map<string, number>();
  const containedBy = new Map<string, string[]>();
  const ready: string[] = [];
  for (const [owner, mentioned] of contains) {
    waiting.set(owner, mentioned.size);
    if (mentioned.size === 0) ready.push(owner);
    for (const inner of mentioned) {
      const list = containedBy.get(inner);
      if (list === undefined) containedBy.set(inner, [owner]);
      else list.push(owner);
    }
  }
  let removed = 0;
  while (ready.length > 0) {
    const done = ready.pop() as string;
    removed += 1;
    for (const owner of containedBy.get(done) ?? []) {
      const left = (waiting.get(owner) as number) - 1;
      waiting.set(owner, left);
      if (left === 0) ready.push(owner);
    }
  }
  if (removed !== contains.size) throw new KitError(code, "a record or variant contains itself");
}

/**
 * R58 (section 2.2): the reserved built-ins.  The grammar checker's `V0_BUILTINS` plus every primitive type name (the
 * v1 types are included: this runner reads the v1 names in every document).  A record, variant or constructor may not
 * be called one of these; a field name is not covered and stays free.
 */
const RESERVED_NAMES: ReadonlySet<string> = new Set([
  ...SCALARS.keys(),
  "Bool", "Int", "Nat", "U8", "U16", "U32", "U64", "I8", "I16", "I32", "I64", "Bytes", "List", "Option", "Result",
  "len", "at", "concat", "fixed", "div", "Some", "None", "Ok", "Err",
]);

/**
 * Read a `types` object.  The rules are those of section 2.2: unique names, an
 * error type has one to 64 cases (unique, name grammar), a record one to 32
 * fields with distinct names, a variant two to 64 constructors with distinct
 * names and zero to 8 fields each, every member type a valid type that names a
 * declared record or variant (never `Int`, never an error type outside
 * `Result`: R117), and no record or variant that contains itself (R108, R118).
 * The whole table is refused with `code` (the caller's category decides which)
 * before any value is read.
 */
export function readTypeTable(raw: unknown, code: KitCode = "corpus"): TypeTable {
  if (typeof raw !== "object" || raw === null || Array.isArray(raw)) {
    throw new KitError(code, "types is not an object");
  }
  const errors = new Map<string, readonly string[]>();
  const data = new Map<string, "record" | "variant">();
  const records = new Map<string, readonly RecordField[]>();
  const variants = new Map<string, readonly VariantCtor[]>();
  const memberTypes = new Map<string, Members>();
  for (const [name, row] of Object.entries(raw as Record<string, unknown>)) {
    if (!NAME.test(name) || RESERVED_NAMES.has(name)) {
      throw new KitError(code, "a type name is not usable");
    }
    if (typeof row !== "object" || row === null || Array.isArray(row)) throw new KitError(code, "a types row is not an object");
    const entry = row as Record<string, unknown>;
    const kind = entry["kind"];
    if (kind === "error") {
      const cases = entry["cases"];
      if (!Array.isArray(cases) || cases.length < 1 || cases.length > 64) throw new KitError(code, "an error type has 1 to 64 cases");
      const seen = new Set<string>();
      for (const item of cases) {
        if (typeof item !== "string" || !NAME.test(item) || seen.has(item)) throw new KitError(code, "an error case is not a unique name");
        seen.add(item);
      }
      errors.set(name, Object.freeze([...cases] as string[]));
    } else if (kind === "record") {
      const fields = entry["fields"];
      if (!Array.isArray(fields) || fields.length < 1 || fields.length > 32) throw new KitError(code, "a record has 1 to 32 fields");
      const read = fields.map((field) => readField(field, code));
      if (new Set(read.map((field) => field.name)).size !== read.length) throw new KitError(code, "a record names a field twice");
      memberTypes.set(name, read.map((field) => field.type));
      data.set(name, "record");
      records.set(name, Object.freeze(read.map((field) => Object.freeze({ name: field.name, type: field.type }))));
    } else if (kind === "variant") {
      const ctors = entry["ctors"];
      if (!Array.isArray(ctors) || ctors.length < 2 || ctors.length > 64) throw new KitError(code, "a variant has 2 to 64 constructors");
      const seenCtors = new Set<string>();
      const texts: string[] = [];
      const normalized: VariantCtor[] = [];
      for (const ctor of ctors) {
        if (!Array.isArray(ctor) || ctor.length !== 2 || typeof ctor[0] !== "string" || !NAME.test(ctor[0]) || RESERVED_NAMES.has(ctor[0])) {
          throw new KitError(code, "a constructor is [name, [types]] with a name in the name grammar");
        }
        const members: unknown = ctor[1];
        if (!Array.isArray(members) || members.length > 8) throw new KitError(code, "a constructor has 0 to 8 fields");
        if (members.some((member) => typeof member !== "string")) throw new KitError(code, "a constructor field is type text");
        if (seenCtors.has(ctor[0])) throw new KitError(code, "a variant names a constructor twice");
        seenCtors.add(ctor[0]);
        texts.push(...(members as string[]));
        normalized.push(Object.freeze({ name: ctor[0], payload: Object.freeze([...(members as string[])]) }));
      }
      memberTypes.set(name, texts);
      data.set(name, "variant");
      variants.set(name, Object.freeze(normalized));
    } else {
      throw new KitError(code, "a types row has an unknown kind");
    }
  }
  // R108, R117: the table is read whole, and before any value, descriptor or expression is read against it.
  checkMembers(memberTypes, errors, code);
  return Object.freeze({
    errors: immutableMap(errors),
    data: immutableMap(data),
    records: immutableMap(records),
    variants: immutableMap(variants),
  });
}

/**
 * Check that every name in `ty` is declared: an error type where a `Result`
 * wants one, a record or variant everywhere else.  A missing name is `code`.
 */
export function checkNames(ty: Ty, table: TypeTable, code: KitCode = "type"): void {
  switch (ty.k) {
    case "Tuple":
      for (const part of ty.of) checkNames(part, table, code);
      return;
    case "List":
      checkNames(ty.of, table, code);
      return;
    case "Option":
      if (ty.of !== null) checkNames(ty.of, table, code);
      return;
    case "Result":
      if (ty.ok !== null) checkNames(ty.ok, table, code);
      if (ty.err !== null && !table.errors.has(ty.err)) throw new KitError(code, "an error type is not declared");
      return;
    case "Name":
      if (!table.data.has(ty.name)) throw new KitError(code, "a type name is not declared");
      return;
    default:
  }
}

// ---------------------------------------------------------------------------
// Levels of a type (R69 (b))
// ---------------------------------------------------------------------------

/**
 * Add to `into` the levels `ty` needs: `Bool`, `Nat`, `Int`, fixed-width types,
 * `Bytes` and `Result<T,E>` are `ir.core` (a `Result` adds the level of `T`); a
 * tuple type is `ir.tuple`; a record, a variant and an `Option<T>` are
 * `ir.data`; `List<T>` is `ir.list`.  Components count too.
 */
export function typeLevels(ty: Ty, into: Set<string>): void {
  switch (ty.k) {
    case "Tuple":
      into.add("ir.tuple");
      for (const part of ty.of) typeLevels(part, into);
      return;
    case "List":
      into.add("ir.list");
      typeLevels(ty.of, into);
      return;
    case "Option":
      into.add("ir.data");
      if (ty.of !== null) typeLevels(ty.of, into);
      return;
    case "Name":
      into.add("ir.data");
      return;
    case "Result":
      into.add("ir.core");
      if (ty.ok !== null) typeLevels(ty.ok, into);
      return;
    default:
      into.add("ir.core");
  }
}

// ---------------------------------------------------------------------------
// Printing and structure
// ---------------------------------------------------------------------------

/**
 * The canonical text of a type.  A `Bytes` width is part of the static type
 * (R51, R73, Appendix A), so `Bytes<2>` prints as such: this is the text of a
 * kit case's `expect.type`.  (R51's remark that a width is "written nowhere"
 * is about the *corpus IR*, whose literals and signatures never state a result
 * width; it does not say the checker forgets one.)  With `plain`, the width is
 * dropped, which only a human-facing message wants.
 */
export function showType(ty: Ty, plain = false): string {
  switch (ty.k) {
    case "Bool":
    case "Int":
    case "Nat":
      return ty.k;
    case "U":
      return `U${ty.w}`;
    case "I":
      return `I${ty.w}`;
    case "Bytes":
      return ty.n === null || plain ? "Bytes" : `Bytes<${ty.n}>`;
    case "Tuple":
      return `(${ty.of.map((part) => showType(part, plain)).join(",")})`;
    case "List":
      return `List<${showType(ty.of, plain)}>`;
    case "Option":
      return `Option<${ty.of === null ? "?" : showType(ty.of, plain)}>`;
    case "Result":
      return `Result<${ty.ok === null ? "?" : showType(ty.ok, plain)},${ty.err ?? "?"}>`;
    case "Name":
      return ty.name;
  }
}

/** Structural equality, widths included. */
export function sameType(a: Ty, b: Ty): boolean {
  if (a.k !== b.k) return false;
  switch (a.k) {
    case "U":
    case "I":
      return a.w === (b as typeof a).w;
    case "Bytes":
      return a.n === (b as typeof a).n;
    case "Tuple": {
      const other = b as typeof a;
      return a.of.length === other.of.length && a.of.every((part, i) => sameType(part, other.of[i] as Ty));
    }
    case "List":
      return sameType(a.of, (b as typeof a).of);
    case "Option": {
      const other = (b as typeof a).of;
      return a.of === null || other === null ? a.of === other : sameType(a.of, other);
    }
    case "Result": {
      const other = b as typeof a;
      const okSame = a.ok === null || other.ok === null ? a.ok === other.ok : sameType(a.ok, other.ok);
      return okSame && a.err === other.err && (a.cands ?? []).join(",") === (other.cands ?? []).join(",");
    }
    case "Name":
      return a.name === (b as typeof a).name;
    default:
      return true;
  }
}

/** Does `ty` mention an undetermined component (a bare `ok`, a bare `err`)? */
export function isUndetermined(ty: Ty): boolean {
  switch (ty.k) {
    case "Result":
      return ty.ok === null || ty.err === null || isUndetermined(ty.ok);
    case "Option":
      return ty.of === null || isUndetermined(ty.of);
    case "Tuple":
      return ty.of.some(isUndetermined);
    case "List":
      return isUndetermined(ty.of);
    default:
      return false;
  }
}

/**
 * Does `==` mean something on `ty` at the levels this lane implements?  `Bool`, every integer type, `Bytes`, `Result`
 * and a tuple of such types.  (Records, variants and `Option` have a structural `==` too, but they are `ir.data`;
 * `List` is `ir.list`; the ordering tags are defined on integers only.)
 */
export function hasEquality(ty: Ty): boolean {
  switch (ty.k) {
    case "Bool":
    case "Int":
    case "Nat":
    case "U":
    case "I":
    case "Bytes":
      return true;
    case "Result":
      return ty.ok === null || hasEquality(ty.ok);
    case "Tuple":
      return ty.of.every(hasEquality);
    default:
      return false;
  }
}

/** Is `ty` a fixed-width integer type? */
export function isFixed(ty: Ty): ty is { readonly k: "U" | "I"; readonly w: Width } {
  return ty.k === "U" || ty.k === "I";
}

/** Is `ty` `Nat` or `Int` (the exact, unbounded-in-principle integers)? */
export function isExact(ty: Ty): boolean {
  return ty.k === "Nat" || ty.k === "Int";
}

/** Is `ty` any integer type? */
export function isInteger(ty: Ty): boolean {
  return isFixed(ty) || isExact(ty);
}

// ---------------------------------------------------------------------------
// flows and unify (R51)
// ---------------------------------------------------------------------------

/** Can a value of error type `err` (or an undetermined one with `cands`) stand where `target` is wanted? */
export function errorsMeet(a: { err: string | null; cands?: readonly string[] }, b: { err: string | null; cands?: readonly string[] }): string | null | undefined {
  if (a.err !== null && b.err !== null) return a.err === b.err ? a.err : undefined;
  if (a.err === null && b.err === null) {
    if (a.cands === undefined) return b.cands === undefined ? null : b.cands.length === 1 ? (b.cands[0] as string) : null;
    if (b.cands === undefined) return a.cands.length === 1 ? (a.cands[0] as string) : null;
    const both = a.cands.filter((name) => (b.cands as readonly string[]).includes(name));
    return both.length === 0 ? undefined : both.length === 1 ? (both[0] as string) : null;
  }
  const known = a.err !== null ? a : b;
  const open = a.err !== null ? b : a;
  if (open.cands !== undefined && !open.cands.includes(known.err as string)) return undefined;
  return known.err;
}

/**
 * `flows(s, t)`: a value of type `s` may be used where `t` is wanted (R51).
 * A type flows to itself; `Nat` to `Int`; `Bytes<N>` to `Bytes`; `Option` and
 * `Result` lift by their payload (the same error type); nothing else -- a
 * tuple, a record, a variant and a list are invariant.
 */
export function flows(s: Ty, t: Ty): boolean {
  if (sameType(s, t)) return true;
  if (s.k === "Nat" && t.k === "Int") return true;
  if (s.k === "Bytes" && t.k === "Bytes") return t.n === null;
  if (s.k === "Option" && t.k === "Option") return s.of === null || t.of === null ? true : flows(s.of, t.of);
  if (s.k === "Result" && t.k === "Result") {
    const payload = s.ok === null || t.ok === null ? true : flows(s.ok, t.ok);
    return payload && errorsMeet(s, t) !== undefined;
  }
  return false;
}

/**
 * `unify(a, b)`: the common type (R51's `common_type`), or `null` when there is
 * none.  Equal types; `Nat` and `Int` to `Int`; two `Bytes` types of different
 * widths to plain `Bytes` (but a literal width against a named static width is
 * not unified); `Option` and `Result` by their payloads.
 */
export function unify(a: Ty, b: Ty): Ty | null {
  if (sameType(a, b)) return a;
  if ((a.k === "Nat" && b.k === "Int") || (a.k === "Int" && b.k === "Nat")) return INT;
  if (a.k === "Bytes" && b.k === "Bytes") {
    if ((typeof a.n === "string") !== (typeof b.n === "string") && a.n !== null && b.n !== null) return null;
    return BYTES;
  }
  if (a.k === "Option" && b.k === "Option") {
    if (a.of === null) return b;
    if (b.of === null) return a;
    const inner = unify(a.of, b.of);
    return inner === null ? null : { k: "Option", of: inner };
  }
  if (a.k === "Result" && b.k === "Result") {
    const ok = a.ok === null ? b.ok : b.ok === null ? a.ok : unify(a.ok, b.ok);
    if (ok === null && a.ok !== null && b.ok !== null) return null;
    const err = errorsMeet(a, b);
    if (err === undefined) return null;
    const cands = a.err === null && b.err === null ? commonCands(a, b) : undefined;
    return cands === undefined ? { k: "Result", ok, err } : { k: "Result", ok, err, cands };
  }
  return null;
}

/**
 * R96 to R98: the **common type of a fault row** (a rewrite and the parameter it replaces, a `post` or `replace`
 * expression and the op's result, and each branch of an `if` or arm of a `match` against the declared type of its
 * position), or `null`.
 *
 * At the top, and under `Option` and `Result`, this is R94's relation, which is `unify` (R51): equal types, `Nat` and
 * `Int` to `Int`, two `Bytes` types of different or forgotten width to plain `Bytes`.  Under a **tuple** it is the
 * narrower relation of R96, which lifts only what a fault template needs: equal types, `Nat` and `Int` (to `Int`),
 * `Option` and `Result` whose components are related the same way (a `Result` with the same error type or an
 * undetermined one, R97), and a nested tuple likewise.  `Bytes` types of different width do **not** unify there
 * (R67's second test: a one-byte literal in a `Bytes<2>` component is refused), and the narrowing holds at every
 * depth below a tuple.  An undetermined component (a bare `ok`, a bare `err`) has a common type with whatever stands
 * opposite it, and the common type takes the determined side (R97).
 */
export function faultCommon(a: Ty, b: Ty, narrow = false): Ty | null {
  if (a.k === "Tuple" && b.k === "Tuple") {
    if (a.of.length !== b.of.length) return null;
    const parts: Ty[] = [];
    for (let i = 0; i < a.of.length; i += 1) {
      const part = faultCommon(a.of[i] as Ty, b.of[i] as Ty, true);
      if (part === null) return null;
      parts.push(part);
    }
    return { k: "Tuple", of: parts };
  }
  if (a.k === "Result" && b.k === "Result") {
    let ok: Ty | null;
    if (a.ok === null) ok = b.ok;
    else if (b.ok === null) ok = a.ok;
    else {
      ok = faultCommon(a.ok, b.ok, narrow);
      if (ok === null) return null;
    }
    const err = errorsMeet(a, b);
    if (err === undefined) return null;
    const cands = a.err === null && b.err === null ? commonCands(a, b) : undefined;
    return cands === undefined ? { k: "Result", ok, err } : { k: "Result", ok, err, cands };
  }
  if (a.k === "Option" && b.k === "Option") {
    if (a.of === null) return b;
    if (b.of === null) return a;
    const inner = faultCommon(a.of, b.of, narrow);
    return inner === null ? null : { k: "Option", of: inner };
  }
  if (a.k === "Bytes" && b.k === "Bytes" && narrow) return sameType(a, b) ? a : null;
  return unify(a, b);
}

function commonCands(a: { cands?: readonly string[] }, b: { cands?: readonly string[] }): readonly string[] | undefined {
  if (a.cands === undefined) return b.cands;
  if (b.cands === undefined) return a.cands;
  return a.cands.filter((name) => (b.cands as readonly string[]).includes(name));
}

// ---------------------------------------------------------------------------
// Static widths of ops (R70)
// ---------------------------------------------------------------------------

/**
 * Replace each named width `N` of `ty` by the width at its position in `names`
 * (R70: a `subject_op` call site substitutes its static widths into the op's
 * signature before typing the arguments).
 */
export function substituteWidths(ty: Ty, names: readonly string[], widths: readonly number[]): Ty {
  const go = (t: Ty): Ty => {
    switch (t.k) {
      case "Bytes": {
        if (typeof t.n !== "string") return t;
        const index = names.indexOf(t.n);
        return index < 0 ? t : { k: "Bytes", n: widths[index] as number };
      }
      case "Tuple":
        return { k: "Tuple", of: t.of.map(go) };
      case "List":
        return { k: "List", of: go(t.of) };
      case "Option":
        return t.of === null ? t : { k: "Option", of: go(t.of) };
      case "Result":
        return t.ok === null ? t : { ...t, ok: go(t.ok) };
      default:
        return t;
    }
  };
  return go(ty);
}

/**
 * Leave every named width unstated: `Bytes<N>` becomes plain `Bytes` (R70 for a
 * fault row, which has no call site, and for the stand-in of a `v2-ir` case).
 */
export function eraseNamedWidths(ty: Ty): Ty {
  const go = (t: Ty): Ty => {
    switch (t.k) {
      case "Bytes":
        return typeof t.n === "string" ? BYTES : t;
      case "Tuple":
        return { k: "Tuple", of: t.of.map(go) };
      case "List":
        return { k: "List", of: go(t.of) };
      case "Option":
        return t.of === null ? t : { k: "Option", of: go(t.of) };
      case "Result":
        return t.ok === null ? t : { ...t, ok: go(t.ok) };
      default:
        return t;
    }
  };
  return go(ty);
}

/** The number of bits of a fixed-width type, or `undefined`. */
export function widthOf(ty: Ty): Width | undefined {
  return ty.k === "U" || ty.k === "I" ? ty.w : undefined;
}

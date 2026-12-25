/**
 * table — event-driven control machines (spec F01 "Table Runtime", F07
 * `control/v1`).
 *
 * The Rust package compiles a definition to static tables; this module reads
 * the same definition from its `.states.json` form and follows the same rules,
 * so a server can migrate one side at a time and still agree with the other:
 *
 *   (state, event) --> rows of the pair, in declaration order
 *                        | guard absent, or the resolver says true
 *                        v
 *                      new state + effect names (for the caller to run)
 *
 * The shared proof is the vector file: every state, every event, every
 * combination of guard answers, and the result. Both languages must produce it.
 *
 * Nothing here reads a file or a clock. The caller passes text in.
 *
 * Names are part of the trust boundary: they are pasted into the vector file
 * and the diagram here, and into source code by the Rust compiler. The reader
 * takes plain identifiers only (the grammar of Rust's `state_machine::names`)
 * and the writers check again. Nothing is escaped into shape.
 *
 * @module table
 */

import { SmError, StateMachineError } from "./errors.js";

/** One transition of a control machine. */
export interface ControlTransition {
  readonly from: string;
  readonly on: string;
  readonly to: string;
  readonly guard: string | null;
  readonly actions: readonly string[];
}

/** A `control/v1` definition, already validated for shape. */
export interface ControlDefinition {
  readonly name: string;
  readonly initial: string;
  readonly alphabet: readonly string[];
  readonly guards: readonly string[];
  readonly states: readonly { readonly id: string; readonly final: boolean }[];
  readonly transitions: readonly ControlTransition[];
  readonly refusals: readonly { readonly from: string; readonly on: string }[];
}

// ---------------------------------------------------------------------------
// Limits
// ---------------------------------------------------------------------------

// The reader's limits are those of the Rust readers.
const MAX_SOURCE_BYTES = 256 * 1024;
const MAX_STATES = 4096;
const MAX_ITEMS = 4096;
const MAX_TRANSITIONS = 16_384;
// And what `check` and `vectorsJson` will walk and return.
const MAX_PAIRS = 65_536;
const MAX_FINDINGS = 256;
const MAX_VECTORS = 131_072;

/** Outside text in a message: cut short, and quoted so it stays on its line. */
const quote = (value: string) => JSON.stringify(String(value).slice(0, 64));

function within(
  count: number,
  max: number,
  code: SmError,
  what: string,
): void {
  if (count > max) {
    throw new StateMachineError(code, `control definition: too many ${what}`);
  }
}

// ---------------------------------------------------------------------------
// Names
// ---------------------------------------------------------------------------

// `$` without the `m` flag is the true end of the string in JavaScript.
const IDENTIFIER = /^[A-Za-z][A-Za-z0-9_-]{0,127}$/;

/** Every string of a definition that a writer may emit, references included. */
function namesOf(definition: ControlDefinition): string[] {
  return [
    definition.name,
    definition.initial,
    ...definition.states.map((s) => s.id),
    ...definition.alphabet,
    ...definition.guards,
    ...definition.transitions.flatMap((t) => [
      t.from,
      t.on,
      t.to,
      ...(t.guard === null ? [] : [t.guard]),
      ...t.actions,
    ]),
    ...definition.refusals.flatMap((r) => [r.from, r.on]),
  ];
}

const isName = (value: unknown) =>
  typeof value === "string" && IDENTIFIER.test(value);

/**
 * What the writers check for themselves, since a definition may be built by
 * hand: every string is an identifier and every reference is declared.
 */
function assertNames(definition: ControlDefinition): void {
  const bad = namesOf(definition).find((name) => !isName(name));
  if (bad !== undefined) {
    throw new StateMachineError(
      SmError.INVALID_NAME,
      "control definition: a name is not an identifier",
      bad,
    );
  }
  const states = new Set(definition.states.map((s) => s.id));
  const events = new Set(definition.alphabet);
  const guards = new Set(definition.guards);
  const declared = (name: string, set: Set<string>, code: SmError) => {
    if (!set.has(name)) {
      throw new StateMachineError(
        code,
        "control definition: a reference is not declared",
        name,
      );
    }
  };
  declared(definition.initial, states, SmError.UNKNOWN_STATE);
  for (const t of definition.transitions) {
    declared(t.from, states, SmError.UNKNOWN_STATE);
    declared(t.to, states, SmError.UNKNOWN_STATE);
    declared(t.on, events, SmError.UNKNOWN_SYMBOL);
    if (t.guard !== null) declared(t.guard, guards, SmError.UNKNOWN_SYMBOL);
  }
  for (const r of definition.refusals) {
    declared(r.from, states, SmError.UNKNOWN_STATE);
    declared(r.on, events, SmError.UNKNOWN_SYMBOL);
  }
}

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

type JsonObject = Record<string, unknown>;

function fail(message: string): never {
  throw new Error(`control definition: ${message}`);
}

function object(value: unknown, where: string, allowed: string[]): JsonObject {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    fail(`${where} must be an object`);
  }
  for (const key of Object.keys(value)) {
    if (!allowed.includes(key)) {
      fail(`${where} has the unknown field ${quote(key)}`);
    }
  }
  return value as JsonObject;
}

function text(value: unknown, where: string): string {
  if (typeof value !== "string" || value === "") {
    fail(`${where} must be a non-empty string`);
  }
  return value;
}

function list(
  value: unknown,
  where: string,
  max: number,
  code: SmError,
): unknown[] {
  if (value === undefined) return [];
  if (!Array.isArray(value)) fail(`${where} must be an array`);
  within(value.length, max, code, where);
  return value;
}

/** The size of `source` as UTF-8, which is what the Rust readers limit. */
function utf8Bytes(source: string): number {
  let bytes = 0;
  for (const ch of source) {
    const point = ch.codePointAt(0)!;
    bytes += point < 0x80 ? 1 : point < 0x800 ? 2 : point < 0x10000 ? 3 : 4;
  }
  return bytes;
}

/**
 * `JSON.parse` keeps the last of two equal keys, so a reviewer could see one
 * value and run another. The Rust reader refuses the text; so does this.
 * `source` has already parsed, so only strings and punctuation matter.
 */
function assertUniqueKeys(source: string): void {
  const token = /"[^"\\]*(?:\\[\s\S][^"\\]*)*"|[{}[\],]/g;
  // One entry per open container: an object's keys, or null for an array.
  const open: (Set<string> | null)[] = [];
  let expectKey = false;
  for (const [found] of source.matchAll(token)) {
    if (found === "{") {
      open.push(new Set());
      expectKey = true;
    } else if (found === "[") {
      open.push(null);
      expectKey = false;
    } else if (found === "}" || found === "]") {
      open.pop();
      expectKey = false;
    } else if (found === ",") {
      expectKey = open[open.length - 1] !== null;
    } else if (expectKey) {
      // Compared decoded: "n\u0061me" is "name".
      const key = JSON.parse(found) as string;
      const keys = open[open.length - 1]!;
      if (keys.has(key)) fail(`duplicate key ${quote(key)}`);
      keys.add(key);
      expectKey = false;
    }
  }
}

function parse(source: string): unknown {
  within(
    source.length > MAX_SOURCE_BYTES ? source.length : utf8Bytes(source),
    MAX_SOURCE_BYTES,
    SmError.DEFINITION_LIMIT_EXCEEDED,
    "bytes of source",
  );
  let value: unknown;
  try {
    value = JSON.parse(source);
  } catch {
    // The engine's message quotes the input.
    fail("not valid JSON");
  }
  assertUniqueKeys(source);
  return value;
}

function flag(value: unknown, where: string): boolean {
  if (value === undefined) return false;
  if (typeof value !== "boolean") fail(`${where} must be a boolean`);
  return value;
}

function unique(values: string[], where: string): string[] {
  if (new Set(values).size !== values.length) fail(`${where} has a duplicate`);
  return values;
}

/** Parse the `.states.json` form of a `control/v1` definition. */
export function definitionFromStatesJson(source: string): ControlDefinition {
  const root = object(parse(source), "root", [
    "format",
    "name",
    "kind",
    "profile",
    "initial",
    "alphabet",
    "guards",
    "states",
    "transitions",
    "refusals",
  ]);
  if (root.format !== "state-machine/v1") fail("unknown format");
  if (root.kind !== "transducer") fail("kind must be transducer");
  if (root.profile !== "control/v1") fail("profile must be control/v1");

  const alphabet = unique(
    list(root.alphabet, "alphabet", MAX_ITEMS, SmError.SYMBOL_LIMIT_EXCEEDED).map((e) => text(e, "alphabet entry")),
    "alphabet",
  );
  const guards = unique(
    list(root.guards, "guards", MAX_ITEMS, SmError.SYMBOL_LIMIT_EXCEEDED).map((g) =>
      text(object(g, "guard", ["id"]).id, "guard id"),
    ),
    "guards",
  );
  const initialFlags: string[] = [];
  const states = list(
    root.states,
    "states",
    MAX_STATES,
    SmError.STATE_LIMIT_EXCEEDED,
  ).map((entry) => {
    const state = object(entry, "state", [
      "id",
      "initial",
      "final",
      "accepting",
      "external_entry",
    ]);
    const id = text(state.id, "state id");
    if (flag(state.initial, "initial")) initialFlags.push(id);
    const final = flag(state.final, "final");
    const accepting = flag(state.accepting, "accepting");
    return { id, final: final || accepting };
  });
  const ids = unique(
    states.map((s) => s.id),
    "states",
  );
  const initial = text(root.initial, "initial");
  if (initialFlags.length !== 1 || initialFlags[0] !== initial) {
    fail("exactly the initial state must be flagged initial");
  }
  const stateSet = new Set(ids);
  const eventSet = new Set(alphabet);
  const guardSet = new Set(guards);
  if (!stateSet.has(initial)) fail("initial is not a state");

  const known = (value: unknown, set: Set<string>, where: string) => {
    const name = text(value, where);
    if (!set.has(name)) fail(`${where} names the unknown ${quote(name)}`);
    return name;
  };
  const transitions = list(
    root.transitions,
    "transitions",
    MAX_TRANSITIONS,
    SmError.TRANSITION_LIMIT_EXCEEDED,
  ).map((entry) => {
    const t = object(entry, "transition", [
      "from",
      "on",
      "to",
      "guard",
      "actions",
    ]);
    return {
      from: known(t.from, stateSet, "transition from"),
      on: known(t.on, eventSet, "transition on"),
      to: known(t.to, stateSet, "transition to"),
      guard:
        t.guard === undefined ? null : known(t.guard, guardSet, "guard"),
      actions: list(
        t.actions,
        "actions",
        MAX_ITEMS,
        SmError.SYMBOL_LIMIT_EXCEEDED,
      ).map((a) => text(a, "action")),
    };
  });
  const refusals = list(
    root.refusals,
    "refusals",
    MAX_TRANSITIONS,
    SmError.TRANSITION_LIMIT_EXCEEDED,
  ).map((entry) => {
    const r = object(entry, "refusal", ["from", "on"]);
    return {
      from: known(r.from, stateSet, "refusal from"),
      on: known(r.on, eventSet, "refusal on"),
    };
  });
  unique(
    refusals.map((r) => `${r.from}\0${r.on}`),
    "refusals",
  );

  const definition = {
    name: text(root.name, "name"),
    initial,
    alphabet,
    guards,
    states,
    transitions,
    refusals,
  };
  assertNames(definition);
  return definition;
}

// ---------------------------------------------------------------------------
// Running
// ---------------------------------------------------------------------------

/** A transition that was taken. */
export interface TableStep {
  readonly from: string;
  readonly event: string;
  readonly to: string;
  readonly effects: readonly string[];
}

/** Why a step did not move the machine; the state is unchanged. */
export type TableError = "refused" | "blocked" | "unlisted";

export type TableResult =
  | { readonly ok: true; readonly step: TableStep }
  | { readonly ok: false; readonly error: TableError };

/** One running instance of a definition: a state and an optional short trace. */
export class TableRun {
  private current: string;
  private limit = 0;
  private readonly kept: TableStep[] = [];

  /** A machine in `state`, by default the initial one. Nothing is run. */
  constructor(
    private readonly definition: ControlDefinition,
    state: string = definition.initial,
  ) {
    this.current = this.declared(state);
  }

  private declared(state: string): string {
    if (!this.definition.states.some((s) => s.id === state)) {
      throw new Error(`unknown state ${quote(state)}`);
    }
    return state;
  }

  get state(): string {
    return this.current;
  }

  get isFinal(): boolean {
    return this.definition.states.some((s) => s.id === this.current && s.final);
  }

  /** Move without running anything (replaying a journal). */
  setCurrentState(state: string): void {
    this.current = this.declared(state);
  }

  /** Keep the last `limit` steps; zero, the default, keeps none. */
  setTraceLimit(limit: number): void {
    this.limit = limit;
    this.kept.splice(0, Math.max(0, this.kept.length - limit));
  }

  get trace(): readonly TableStep[] {
    return [...this.kept];
  }

  /** Take the first row for (state, event) whose guard holds. */
  step(event: string, guard: (name: string) => boolean): TableResult {
    const from = this.current;
    let listed = false;
    for (const row of this.definition.transitions) {
      if (row.from !== from || row.on !== event) continue;
      listed = true;
      if (row.guard === null || guard(row.guard)) {
        const step = { from, event, to: row.to, effects: row.actions };
        this.current = row.to;
        if (this.limit > 0) {
          this.kept.push(step);
          if (this.kept.length > this.limit) this.kept.shift();
        }
        return { ok: true, step };
      }
    }
    if (listed) return { ok: false, error: "blocked" };
    const refused = this.definition.refusals.some(
      (r) => r.from === from && r.on === event,
    );
    return { ok: false, error: refused ? "refused" : "unlisted" };
  }
}

/**
 * The closedness check at binding time: every guard and effect name has
 * exactly one function, and every function is used. Throws otherwise.
 */
export function checkBindings(
  definition: ControlDefinition,
  bindings: {
    readonly guards: Readonly<Record<string, unknown>>;
    readonly effects: Readonly<Record<string, unknown>>;
  },
): void {
  const compare = (
    kind: string,
    used: string[],
    given: Readonly<Record<string, unknown>>,
  ) => {
    const wanted = new Set(used);
    for (const name of wanted) {
      if (!Object.hasOwn(given, name) || typeof given[name] !== "function") {
        throw new Error(`no function for ${kind} ${quote(name)}`);
      }
    }
    for (const name of Object.keys(given)) {
      if (!wanted.has(name)) throw new Error(`unused ${kind} ${quote(name)}`);
    }
  };
  compare(
    "guard",
    definition.transitions.flatMap((t) => (t.guard === null ? [] : [t.guard])),
    bindings.guards,
  );
  compare(
    "effect",
    definition.transitions.flatMap((t) => t.actions),
    bindings.effects,
  );
}

// ---------------------------------------------------------------------------
// Checking
// ---------------------------------------------------------------------------

export type FindingKind =
  | "unhandled-pair"
  | "refused-and-handled"
  | "guarded-without-fallback"
  | "shadowed-transition"
  | "unreachable"
  | "no-path-to-final"
  | "unused-guard"
  | "bad-name"
  | "too-large"
  | "truncated";

/** One thing wrong: what, and where (`state event`, a state, or a name). */
export interface Finding {
  readonly kind: FindingKind;
  readonly at: string;
}

function walk(start: string[], edges: [string, string][]): Set<string> {
  const next = new Map<string, string[]>();
  for (const [from, to] of edges) {
    const found = next.get(from);
    if (found === undefined) next.set(from, [to]);
    else found.push(to);
  }
  const seen = new Set(start);
  const todo = [...start];
  for (let state = todo.pop(); state !== undefined; state = todo.pop()) {
    for (const to of next.get(state) ?? []) {
      if (!seen.has(to)) {
        seen.add(to);
        todo.push(to);
      }
    }
  }
  return seen;
}

/** One (state, event) pair: its rows in declaration order, and refusals. */
interface Pair {
  readonly rows: ControlTransition[];
  refusals: number;
}

const NOTHING: Pair = { rows: [], refusals: 0 };

/** Group once, so that walking the pairs does not rescan every row. */
function pairsOf(
  definition: ControlDefinition,
): (state: string, event: string) => Pair {
  const states = new Map<string, Map<string, Pair>>();
  const at = (state: string, event: string) => {
    let events = states.get(state);
    if (events === undefined) states.set(state, (events = new Map()));
    let pair = events.get(event);
    if (pair === undefined) events.set(event, (pair = { rows: [], refusals: 0 }));
    return pair;
  };
  for (const t of definition.transitions) at(t.from, t.on).rows.push(t);
  for (const r of definition.refusals) at(r.from, r.on).refusals++;
  return (state, event) => states.get(state)?.get(event) ?? NOTHING;
}

/** How many (state, event) pairs the definition spans. */
function pairCount(definition: ControlDefinition): number {
  return (
    new Set(definition.states.map((s) => s.id)).size *
    new Set(definition.alphabet).size
  );
}

/**
 * Exhaustiveness, reachability and closedness; empty is a pass. Unknown states,
 * events and undeclared guards are already rejected by the reader.
 *
 * The answer is bounded: a definition with more than 65,536 pairs gets the
 * single finding `too-large`, and past 256 findings a last one, `truncated`,
 * counts the rest.
 */
export function check(definition: ControlDefinition): Finding[] {
  const size = pairCount(definition);
  if (size > MAX_PAIRS) {
    return [{ kind: "too-large", at: `${size} state and event pairs` }];
  }
  const findings: Finding[] = [];
  let omitted = 0;
  const add = (kind: FindingKind, at: string) => {
    if (findings.length < MAX_FINDINGS) findings.push({ kind, at });
    else omitted++;
  };
  const states = [...new Set(definition.states.map((s) => s.id))].sort();
  const events = [...new Set(definition.alphabet)].sort();
  const pairs = pairsOf(definition);

  for (const state of states) {
    for (const event of events) {
      const { rows, refusals } = pairs(state, event);
      const refused = refusals > 0;
      if (refused && rows.length > 0) {
        add("refused-and-handled", `${state} ${event}`);
      } else if (rows.length === 0) {
        if (!refused) add("unhandled-pair", `${state} ${event}`);
      } else if (rows[rows.length - 1]?.guard !== null) {
        add("guarded-without-fallback", `${state} ${event}`);
      }
      if (rows.slice(0, -1).some((t) => t.guard === null)) {
        add("shadowed-transition", `${state} ${event}`);
      }
    }
  }

  const edges = definition.transitions.map(
    (t): [string, string] => [t.from, t.to],
  );
  const entered = walk([definition.initial], edges);
  const finishing = walk(
    definition.states.filter((s) => s.final).map((s) => s.id),
    edges.map(([from, to]): [string, string] => [to, from]),
  );
  for (const state of states) {
    if (!entered.has(state)) add("unreachable", state);
    if (!finishing.has(state)) add("no-path-to-final", state);
  }

  const used = new Set(definition.transitions.map((t) => t.guard));
  for (const guard of definition.guards) {
    if (!used.has(guard)) add("unused-guard", guard);
  }
  for (const name of new Set(namesOf(definition))) {
    if (!isName(name)) add("bad-name", name);
  }
  if (omitted > 0) {
    findings.push({ kind: "truncated", at: `${omitted} more findings` });
  }
  return findings;
}

// ---------------------------------------------------------------------------
// Drawing
// ---------------------------------------------------------------------------

const clean = (value: string) => value.replace(/[":;\\\n\r]/g, " ");

/** The same Mermaid text the Rust package writes. */
export function toMermaid(definition: ControlDefinition): string {
  assertNames(definition);
  const id = (name: string) => name.replaceAll("-", "_");
  const states = [...definition.states].sort((a, b) => (a.id < b.id ? -1 : 1));
  const byPair = (t: ControlTransition) => `${t.from}\0${t.on}`;
  const rows = [...definition.transitions].sort((a, b) => {
    const [x, y] = [byPair(a), byPair(b)];
    return x < y ? -1 : x > y ? 1 : 0;
  });
  let out = "stateDiagram-v2\n";
  for (const s of states) out += `    state "${s.id}" as ${id(s.id)}\n`;
  out += `    [*] --> ${id(definition.initial)}\n`;
  for (const t of rows) {
    let label = t.on;
    if (t.guard !== null) label += ` [${t.guard}]`;
    if (t.actions.length > 0) label += ` / ${t.actions.join(", ")}`;
    out += `    ${id(t.from)} --> ${id(t.to)} : ${clean(label)}\n`;
  }
  for (const s of states) {
    if (s.final) out += `    ${id(s.id)} --> [*]\n`;
  }
  return out;
}

/** Whether `document` embeds this definition's diagram exactly. */
export function diagramIsCurrent(
  document: string,
  definition: ControlDefinition,
): boolean {
  return document
    .replaceAll("\r\n", "\n")
    .includes(
      `<!-- state-diagram:${definition.name} -->\n\`\`\`mermaid\n` +
        `${toMermaid(definition)}\`\`\`\n<!-- /state-diagram -->\n`,
    );
}

// ---------------------------------------------------------------------------
// Vectors
// ---------------------------------------------------------------------------

/**
 * The shared vector file, byte for byte what Rust's `table::vectors_json`
 * writes: one vector per line, states and events sorted by name, every
 * combination of answers for the guards a pair uses.
 */
export function vectorsJson(definition: ControlDefinition): string {
  within(
    pairCount(definition),
    MAX_PAIRS,
    SmError.TABLE_LIMIT_EXCEEDED,
    "state and event pairs",
  );
  assertNames(definition);
  // Every value written below is one of the strings just checked.
  const json = (value: string) => JSON.stringify(value);
  const pairs = pairsOf(definition);
  const lines: string[] = [];
  for (const state of definition.states.map((s) => s.id).sort()) {
    for (const event of [...definition.alphabet].sort()) {
      const { rows, refusals } = pairs(state, event);
      const guards = [
        ...new Set(rows.flatMap((t) => (t.guard === null ? [] : [t.guard]))),
      ];
      if (guards.length > 8) throw new Error("too many guards on one pair");
      within(
        lines.length + (1 << guards.length),
        MAX_VECTORS,
        SmError.TABLE_LIMIT_EXCEEDED,
        "vectors",
      );
      const bit = new Map(guards.map((g, i) => [g, i]));
      for (let answers = 0; answers < 1 << guards.length; answers++) {
        const holds = (i: number) => (answers & (1 << i)) !== 0;
        // The same choice as `TableRun.step`.
        const row = rows.find(
          (t) => t.guard === null || holds(bit.get(t.guard)!),
        );
        const given = guards
          .map((g, i) => `${json(g)}: ${holds(i)}`)
          .join(", ");
        const outcome =
          row !== undefined
            ? `"next": ${json(row.to)}`
            : `"error": ${json(rows.length > 0 ? "blocked" : refusals > 0 ? "refused" : "unlisted")}`;
        const effects = (row?.actions ?? []).map(json).join(", ");
        lines.push(
          `  {"state": ${json(state)}, "event": ${json(event)}, "guards": {${given}}, ` +
            `${outcome}, "effects": [${effects}]}`,
        );
      }
    }
  }
  return (
    `{"machine": ${json(definition.name)}, "vectors": [\n` +
    `${lines.join(",\n")}\n]}\n`
  );
}

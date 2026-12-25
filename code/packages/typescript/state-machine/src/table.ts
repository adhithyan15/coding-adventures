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
// Names
// ---------------------------------------------------------------------------

// `$` without the `m` flag is the true end of the string in JavaScript.
const IDENTIFIER = /^[A-Za-z][A-Za-z0-9_-]{0,127}$/;

/** Every name a definition introduces; all other fields refer to these. */
function namesOf(definition: ControlDefinition): string[] {
  return [
    definition.name,
    ...definition.states.map((s) => s.id),
    ...definition.alphabet,
    ...definition.guards,
    ...definition.transitions.flatMap((t) => t.actions),
  ];
}

function assertNames(definition: ControlDefinition): void {
  const bad = namesOf(definition).find((name) => !IDENTIFIER.test(name));
  if (bad !== undefined) {
    throw new StateMachineError(
      SmError.INVALID_NAME,
      "control definition: a name is not an identifier",
      bad,
    );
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
    if (!allowed.includes(key)) fail(`${where} has the unknown field ${key}`);
  }
  return value as JsonObject;
}

function text(value: unknown, where: string): string {
  if (typeof value !== "string" || value === "") {
    fail(`${where} must be a non-empty string`);
  }
  return value;
}

function list(value: unknown, where: string): unknown[] {
  if (value === undefined) return [];
  if (!Array.isArray(value)) fail(`${where} must be an array`);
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
  const root = object(JSON.parse(source), "root", [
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
    list(root.alphabet, "alphabet").map((e) => text(e, "alphabet entry")),
    "alphabet",
  );
  const guards = unique(
    list(root.guards, "guards").map((g) =>
      text(object(g, "guard", ["id"]).id, "guard id"),
    ),
    "guards",
  );
  const initialFlags: string[] = [];
  const states = list(root.states, "states").map((entry) => {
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
  if (!ids.includes(initial)) fail("initial is not a state");

  const known = (value: unknown, set: readonly string[], where: string) => {
    const name = text(value, where);
    if (!set.includes(name)) fail(`${where} names the unknown ${name}`);
    return name;
  };
  const transitions = list(root.transitions, "transitions").map((entry) => {
    const t = object(entry, "transition", [
      "from",
      "on",
      "to",
      "guard",
      "actions",
    ]);
    return {
      from: known(t.from, ids, "transition from"),
      on: known(t.on, alphabet, "transition on"),
      to: known(t.to, ids, "transition to"),
      guard:
        t.guard === undefined ? null : known(t.guard, guards, "guard"),
      actions: list(t.actions, "actions").map((a) => text(a, "action")),
    };
  });
  const refusals = list(root.refusals, "refusals").map((entry) => {
    const r = object(entry, "refusal", ["from", "on"]);
    return {
      from: known(r.from, ids, "refusal from"),
      on: known(r.on, alphabet, "refusal on"),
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
      throw new Error(`unknown state ${state}`);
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
    for (const name of used) {
      if (!Object.hasOwn(given, name) || typeof given[name] !== "function") {
        throw new Error(`no function for ${kind} ${name}`);
      }
    }
    for (const name of Object.keys(given)) {
      if (!used.includes(name)) throw new Error(`unused ${kind} ${name}`);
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
  | "bad-name";

/** One thing wrong: what, and where (`state event`, a state, or a name). */
export interface Finding {
  readonly kind: FindingKind;
  readonly at: string;
}

function walk(start: string[], edges: [string, string][]): Set<string> {
  const seen = new Set(start);
  const todo = [...start];
  for (let state = todo.pop(); state !== undefined; state = todo.pop()) {
    for (const [from, to] of edges) {
      if (from === state && !seen.has(to)) {
        seen.add(to);
        todo.push(to);
      }
    }
  }
  return seen;
}

/**
 * Exhaustiveness, reachability and closedness; empty is a pass. Unknown states,
 * events and undeclared guards are already rejected by the reader.
 */
export function check(definition: ControlDefinition): Finding[] {
  const findings: Finding[] = [];
  const add = (kind: FindingKind, at: string) => findings.push({ kind, at });
  const states = definition.states.map((s) => s.id).sort();
  const events = [...definition.alphabet].sort();

  for (const state of states) {
    for (const event of events) {
      const rows = definition.transitions.filter(
        (t) => t.from === state && t.on === event,
      );
      const refused = definition.refusals.some(
        (r) => r.from === state && r.on === event,
      );
      const at = `${state} ${event}`;
      if (refused && rows.length > 0) add("refused-and-handled", at);
      else if (rows.length === 0) {
        if (!refused) add("unhandled-pair", at);
      } else if (rows[rows.length - 1]?.guard !== null) {
        add("guarded-without-fallback", at);
      }
      if (rows.slice(0, -1).some((t) => t.guard === null)) {
        add("shadowed-transition", at);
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
    if (!IDENTIFIER.test(name)) add("bad-name", name);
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
  assertNames(definition);
  const quoted = (names: readonly string[]) =>
    names.map((n) => `"${n}"`).join(", ");
  const lines: string[] = [];
  for (const state of definition.states.map((s) => s.id).sort()) {
    for (const event of [...definition.alphabet].sort()) {
      const guards: string[] = [];
      for (const t of definition.transitions) {
        if (t.from !== state || t.on !== event || t.guard === null) continue;
        if (!guards.includes(t.guard)) guards.push(t.guard);
      }
      if (guards.length > 8) throw new Error("too many guards on one pair");
      for (let answers = 0; answers < 1 << guards.length; answers++) {
        const holds = (i: number) => (answers & (1 << i)) !== 0;
        const result = new TableRun(definition, state).step(event, (name) =>
          holds(guards.indexOf(name)),
        );
        const given = guards.map((g, i) => `"${g}": ${holds(i)}`).join(", ");
        const outcome = result.ok
          ? `"next": "${result.step.to}"`
          : `"error": "${result.error}"`;
        const effects = result.ok ? result.step.effects : [];
        lines.push(
          `  {"state": "${state}", "event": "${event}", "guards": {${given}}, ` +
            `${outcome}, "effects": [${quoted(effects)}]}`,
        );
      }
    }
  }
  return (
    `{"machine": "${definition.name}", "vectors": [\n` +
    `${lines.join(",\n")}\n]}\n`
  );
}

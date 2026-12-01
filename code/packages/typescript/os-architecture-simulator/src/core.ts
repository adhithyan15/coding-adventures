/** JSON values are the portable vocabulary shared by stimuli, state, and effects. */
export type JsonValue = null | boolean | number | string | JsonValue[] | { [key: string]: JsonValue };

export type JsonRecord = { [key: string]: JsonValue };

// These per-value limits keep recursive validation bounded on deeply nested or
// very wide inputs. They are independent of a run budget, which counts steps.
const MAX_JSON_DEPTH = 64;
const MAX_JSON_NODES = 100_000;
const MAX_JSON_STRING_LENGTH = 1_000_000;
const MAX_JSON_TOTAL_TEXT_CODE_UNITS = 10_000_000;

export interface Stimulus {
  kind: string;
  data: JsonRecord;
}

export interface Effect {
  kind: string;
  data: JsonRecord;
}

export interface Transition {
  state: JsonValue;
  effects: Effect[];
}

/** Profiles define all guest policy; the engine only sequences their reducer. */
export interface Profile {
  readonly id: string;
  initialState(): JsonValue;
  transition(state: JsonValue, tick: number, stimulus: Stimulus): Transition;
}

export interface TraceEvent {
  tick: number;
  profile: string;
  kind: string;
  data: JsonRecord;
}

export interface Snapshot {
  schemaVersion: 1;
  profile: string;
  tick: number;
  state: JsonValue;
  pending: Stimulus[];
  history: Stimulus[];
}

function clone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

/** Sort already-normalized object keys recursively for stable JSON output. */
function canonical(value: JsonValue): JsonValue {
  if (Array.isArray(value)) return value.map(canonical);
  if (value !== null && typeof value === "object") {
    const sorted = Object.create(null) as JsonRecord;
    for (const key of Object.keys(value).sort()) sorted[key] = canonical(value[key]!);
    return sorted;
  }
  return value;
}

interface ValidationBudget {
  nodes: number;
  textCodeUnits: number;
  maxDepth: number;
  enforceAggregateTextLimit?: boolean;
}

interface JsonMetrics {
  nodes: number;
  maxDepth: number;
}

interface MetricsAggregate {
  nodes: number;
  depthCounts: number[];
}

interface StoredStimulus {
  value: Stimulus;
  metrics: JsonMetrics;
}

const SNAPSHOT_FIXED_NODE_COUNT = 6;

function newValidationBudget(enforceAggregateTextLimit = true): ValidationBudget {
  return { nodes: 0, textCodeUnits: 0, maxDepth: 0, enforceAggregateTextLimit };
}

function newMetricsAggregate(): MetricsAggregate {
  return { nodes: 0, depthCounts: new Array<number>(MAX_JSON_DEPTH + 1).fill(0) };
}

function copyMetricsAggregate(source: MetricsAggregate): MetricsAggregate {
  return { nodes: source.nodes, depthCounts: source.depthCounts.slice() };
}

function addMetrics(aggregate: MetricsAggregate, metrics: JsonMetrics): void {
  aggregate.nodes += metrics.nodes;
  aggregate.depthCounts[metrics.maxDepth] = (aggregate.depthCounts[metrics.maxDepth] ?? 0) + 1;
}

function removeMetrics(aggregate: MetricsAggregate, metrics: JsonMetrics): void {
  aggregate.nodes -= metrics.nodes;
  aggregate.depthCounts[metrics.maxDepth] = (aggregate.depthCounts[metrics.maxDepth] ?? 0) - 1;
}

function aggregateMaxDepth(aggregate: MetricsAggregate): number {
  for (let depth = aggregate.depthCounts.length - 1; depth >= 0; depth--) {
    if ((aggregate.depthCounts[depth] ?? 0) > 0) return depth;
  }
  return 0;
}

function assertSnapshotEnvelope(state: JsonMetrics, pending: MetricsAggregate, history: MetricsAggregate): void {
  const nodes = SNAPSHOT_FIXED_NODE_COUNT + state.nodes + pending.nodes + history.nodes;
  if (nodes > MAX_JSON_NODES) {
    throw new Error(`snapshot exceeds maximum JSON node count (${MAX_JSON_NODES})`);
  }

  // Snapshot root is depth 0. State is one level below it; queued and
  // processed stimuli are below their respective array containers.
  const stateDepth = state.maxDepth + 1;
  const pendingDepth = pending.nodes === 0 ? 1 : aggregateMaxDepth(pending) + 2;
  const historyDepth = history.nodes === 0 ? 1 : aggregateMaxDepth(history) + 2;
  if (Math.max(stateDepth, pendingDepth, historyDepth) > MAX_JSON_DEPTH) {
    throw new Error(`snapshot exceeds maximum JSON depth (${MAX_JSON_DEPTH})`);
  }
}

/**
 * Copy JSON data into fresh, canonical containers without invoking accessors
 * or `toJSON`. The machine is deterministic, not a sandbox for Proxy traps or
 * profile code; normal JSON objects and arrays are the supported input shape.
 */
function normalizeJson(value: unknown, label: string, depth = 0, budget: ValidationBudget = newValidationBudget()): JsonValue {
  if (depth > MAX_JSON_DEPTH) throw new Error(`${label} exceeds maximum JSON depth (${MAX_JSON_DEPTH})`);
  budget.maxDepth = Math.max(budget.maxDepth, depth);
  budget.nodes++;
  if (budget.nodes > MAX_JSON_NODES) throw new Error(`${label} exceeds maximum JSON node count (${MAX_JSON_NODES})`);

  if (value === null || typeof value === "boolean") return value;
  if (typeof value === "string") {
    accountText(value, budget, label);
    return value;
  }
  if (typeof value === "number") {
    if (!Number.isFinite(value)) throw new Error(`${label} numbers must be finite`);
    return Object.is(value, -0) ? 0 : value;
  }
  if (typeof value !== "object" || value === null) throw new Error(`${label} must contain only JSON values`);

  const prototype = Object.getPrototypeOf(value);
  if (Array.isArray(value)) {
    if (prototype !== Array.prototype) throw new Error(`${label} arrays must be plain arrays`);
    const length = value.length;
    if (length > MAX_JSON_NODES) throw new Error(`${label} exceeds maximum JSON node count (${MAX_JSON_NODES})`);
    for (const key of Reflect.ownKeys(value)) {
      if (typeof key === "symbol") throw new Error(`${label} cannot contain symbol keys`);
      if (key === "length") continue;
      const index = Number(key);
      if (!Number.isSafeInteger(index) || index < 0 || String(index) !== key || index >= length) {
        throw new Error(`${label} arrays cannot contain extra properties`);
      }
    }
    const result: JsonValue[] = [];
    for (let index = 0; index < length; index++) {
      const descriptor = Object.getOwnPropertyDescriptor(value, String(index));
      if (!descriptor || !descriptor.enumerable || !("value" in descriptor)) {
        throw new Error(`${label} arrays must be dense data arrays without accessors`);
      }
      result.push(normalizeJson(descriptor.value, label, depth + 1, budget));
    }
    return result;
  }

  if (prototype !== Object.prototype && prototype !== null) {
    throw new Error(`${label} records must be plain JSON objects`);
  }
  const keys = Reflect.ownKeys(value);
  if (keys.length > MAX_JSON_NODES) throw new Error(`${label} exceeds maximum JSON node count (${MAX_JSON_NODES})`);
  if (keys.some(key => typeof key === "symbol")) throw new Error(`${label} records cannot contain symbol keys`);
  const stringKeys = keys as string[];
  for (const key of stringKeys) {
    accountText(key, budget, `${label} key`);
  }
  const result = Object.create(null) as JsonRecord;
  for (const key of stringKeys.sort()) {
    const descriptor = Object.getOwnPropertyDescriptor(value, key);
    if (!descriptor || !descriptor.enumerable || !("value" in descriptor)) {
      throw new Error(`${label} records must contain enumerable data properties without accessors`);
    }
    result[key] = normalizeJson(descriptor.value, label, depth + 1, budget);
  }
  return result;
}

function accountText(value: string, budget: ValidationBudget, label: string): void {
  if (value.length > MAX_JSON_STRING_LENGTH) throw new Error(`${label} exceeds maximum length (${MAX_JSON_STRING_LENGTH})`);
  budget.textCodeUnits += value.length;
  if (budget.enforceAggregateTextLimit !== false && budget.textCodeUnits > MAX_JSON_TOTAL_TEXT_CODE_UNITS) {
    throw new Error(`${label} exceeds maximum JSON text (${MAX_JSON_TOTAL_TEXT_CODE_UNITS} code units)`);
  }
}

function normalizeRecord(value: unknown, label: string, budget = newValidationBudget()): JsonRecord {
  const normalized = normalizeJson(value, label, 0, budget);
  if (normalized === null || typeof normalized !== "object" || Array.isArray(normalized)) {
    throw new Error(`${label} must be a JSON record`);
  }
  return normalized;
}

function normalizeStimulus(input: Stimulus): StoredStimulus {
  const inputBudget = newValidationBudget();
  const record = normalizeRecord(input, "stimulus", inputBudget);
  if (typeof record.kind !== "string" || record.kind.length === 0) throw new Error("stimulus kind is required");
  if (record.data === null || typeof record.data !== "object" || Array.isArray(record.data)) {
    throw new Error("stimulus data must be a JSON record");
  }
  // Extras are validated for compatibility with the existing input boundary,
  // then dropped as before. Metrics describe the stimulus actually retained
  // in a snapshot, not those discarded caller properties.
  const value = { kind: record.kind, data: record.data as JsonRecord };
  const metricsBudget = newValidationBudget();
  normalizeJson(value, "stimulus", 0, metricsBudget);
  return { value, metrics: { nodes: metricsBudget.nodes, maxDepth: metricsBudget.maxDepth } };
}

function normalizeSnapshotState(value: unknown): { value: JsonValue; metrics: JsonMetrics } {
  const budget = newValidationBudget();
  const normalized = normalizeJson(value, "profile state", 0, budget);
  return { value: normalized, metrics: { nodes: budget.nodes, maxDepth: budget.maxDepth } };
}

function normalizeProfileId(value: unknown): string {
  if (typeof value !== "string" || value.length === 0) throw new Error("profile ID is required");
  normalizeJson(value, "profile ID");
  return value;
}

/** A bounded, deterministic reducer machine with no OS-specific transitions. */
export class Machine {
  readonly profile: Profile;
  private readonly profileId: string;
  private currentTick = 0;
  private currentState: JsonValue;
  private currentStateMetrics: JsonMetrics;
  private pending: StoredStimulus[] = [];
  private pendingMetrics = newMetricsAggregate();
  private processed: StoredStimulus[] = [];
  private historyMetrics = newMetricsAggregate();
  private trace: TraceEvent[] = [];

  constructor(profile: Profile) {
    this.profileId = normalizeProfileId(profile.id);
    this.profile = profile;
    const initial = normalizeSnapshotState(profile.initialState());
    this.currentState = initial.value;
    this.currentStateMetrics = initial.metrics;
    assertSnapshotEnvelope(this.currentStateMetrics, this.pendingMetrics, this.historyMetrics);
  }

  get tick(): number { return this.currentTick; }
  get state(): JsonValue { return clone(this.currentState); }
  get events(): TraceEvent[] { return clone(this.trace); }

  /** Queue external input; it is consumed before automatically generated ticks. */
  inject(stimulus: Stimulus): void {
    const normalized = normalizeStimulus(stimulus);
    const nextPendingMetrics = copyMetricsAggregate(this.pendingMetrics);
    addMetrics(nextPendingMetrics, normalized.metrics);
    assertSnapshotEnvelope(this.currentStateMetrics, nextPendingMetrics, this.historyMetrics);
    this.pending.push(normalized);
    addMetrics(this.pendingMetrics, normalized.metrics);
  }

  /** Zero is a no-op; negative and fractional budgets are rejected. */
  run(budget: number): TraceEvent[] {
    if (!Number.isSafeInteger(budget) || budget < 0) throw new Error("run budget must be a nonnegative safe integer");
    const start = this.trace.length;
    for (let index = 0; index < budget; index++) this.transitionOnce();
    return this.trace.slice(start).map(clone);
  }

  /** Process one transition; like run(1), an empty queue supplies clock.tick. */
  step(): TraceEvent[] {
    const start = this.trace.length;
    this.transitionOnce();
    return this.trace.slice(start).map(clone);
  }

  snapshot(): Snapshot {
    return {
      schemaVersion: 1,
      profile: this.profileId,
      tick: this.currentTick,
      state: clone(this.currentState),
      pending: this.pending.map(entry => clone(entry.value)),
      history: this.processed.map(entry => clone(entry.value)),
    };
  }

  serialize(): string {
    return JSON.stringify(canonical(this.snapshot() as unknown as JsonValue));
  }

  static restore(profile: Profile, encoded: string): Machine {
    const parsed: unknown = JSON.parse(encoded);
    if (parsed === null || typeof parsed !== "object") throw new Error("snapshot must be an object");
    const envelopeBudget = newValidationBudget(false);
    const normalized = normalizeJson(parsed, "snapshot", 0, envelopeBudget);
    const snapshot = normalized as Partial<Snapshot>;
    const profileId = normalizeProfileId(profile.id);
    if (snapshot.schemaVersion !== 1 || snapshot.profile !== profileId) throw new Error("snapshot schema or profile mismatch");
    if (!Number.isSafeInteger(snapshot.tick) || !Array.isArray(snapshot.history) || !Array.isArray(snapshot.pending)) throw new Error("snapshot fields are invalid");
    const machine = new Machine(profile);
    for (const stimulus of snapshot.history) machine.transitionOnce(normalizeStimulus(stimulus as Stimulus));
    const restoredState = normalizeSnapshotState(snapshot.state);
    if (machine.tick !== snapshot.tick || JSON.stringify(machine.currentState) !== JSON.stringify(restoredState.value)) {
      throw new Error("snapshot state does not match replayed history");
    }
    const pending = snapshot.pending.map(stimulus => normalizeStimulus(stimulus as Stimulus));
    const pendingMetrics = newMetricsAggregate();
    for (const stimulus of pending) addMetrics(pendingMetrics, stimulus.metrics);
    assertSnapshotEnvelope(machine.currentStateMetrics, pendingMetrics, machine.historyMetrics);
    machine.pending = pending;
    machine.pendingMetrics = pendingMetrics;
    return machine;
  }

  static replay(profile: Profile, history: Stimulus[]): Machine {
    const machine = new Machine(profile);
    for (const stimulus of history) machine.transitionOnce(normalizeStimulus(stimulus));
    return machine;
  }

  private transitionOnce(explicit?: StoredStimulus): void {
    if (this.currentTick >= Number.MAX_SAFE_INTEGER) throw new Error("logical tick limit reached");
    const consume = explicit === undefined && this.pending.length > 0;
    const entry = explicit ?? (consume ? this.pending[0]! : normalizeStimulus({ kind: "clock.tick", data: {} }));
    const stimulus = entry.value;
    const nextTick = this.currentTick + 1;
    // Work on isolated JSON copies. A thrown reducer or invalid effect leaves
    // tick, state, queue, history, and trace unchanged.
    const transition = this.profile.transition(clone(this.currentState), nextTick, clone(stimulus));
    const normalizedTransition = normalizeRecord(transition, "profile transition");
    const nextState = normalizeSnapshotState(normalizedTransition.state);
    const effects = normalizedTransition.effects;
    if (!Array.isArray(effects)) throw new Error("profile transition effects must be an array");
    const additions = effects.map((value): TraceEvent => {
      if (value === null || typeof value !== "object" || Array.isArray(value)) throw new Error("profile effect must be a record");
      const effect = value as JsonRecord;
      if (typeof effect.kind !== "string" || effect.kind.length === 0) throw new Error("effect kind is required");
      if (effect.data === null || typeof effect.data !== "object" || Array.isArray(effect.data)) throw new Error("effect data must be a JSON record");
      return { tick: nextTick, profile: this.profileId, kind: effect.kind, data: effect.data as JsonRecord };
    });

    const nextPendingMetrics = copyMetricsAggregate(this.pendingMetrics);
    if (consume) removeMetrics(nextPendingMetrics, entry.metrics);
    const nextHistoryMetrics = copyMetricsAggregate(this.historyMetrics);
    addMetrics(nextHistoryMetrics, entry.metrics);
    assertSnapshotEnvelope(nextState.metrics, nextPendingMetrics, nextHistoryMetrics);

    if (consume) {
      this.pending.shift();
      removeMetrics(this.pendingMetrics, entry.metrics);
    }
    this.currentTick = nextTick;
    this.currentState = nextState.value;
    this.currentStateMetrics = nextState.metrics;
    this.processed.push(entry);
    addMetrics(this.historyMetrics, entry.metrics);
    this.trace.push(...additions);
  }
}

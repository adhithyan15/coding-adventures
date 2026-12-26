/**
 * # Budgets: every dimension of the tree is bounded
 *
 * BR05 §3: "Bounded everything". One frozen {@link DomEnvBudget} belongs to
 * each environment, and every operation checks the limits it could cross
 * *before* it changes anything, so a refused operation leaves the tree as it
 * was.
 *
 * | limit | default | what it stops | CWE |
 * |---|---|---|---|
 * | `maxDepth` | 512 | a chain of nested nodes | 674 |
 * | `maxNodes` | 100,000 | one tree with too many nodes | 400, 770 |
 * | `maxAttributesPerElement` | 256 | attribute flooding | 770 |
 * | `maxNameBytes` | 256 | huge element and attribute names | 770 |
 * | `maxValueBytes` | 1 MiB | huge attribute values | 770 |
 * | `maxTextBytes` | 4 MiB | huge text nodes | 770 |
 * | `maxTextOutputBytes` | 16 MiB | one `textContent` result, however many nodes share a stored string | 400, 770 |
 * | `maxTreeBytes` | 64 MiB | all text, attribute names and attribute values stored in one tree | 400, 770 |
 * | `maxListenersPerTarget` | 1,024 | listeners and `on…` handlers on one target | 770 |
 * | `maxListeners` | 200,000 | those of one tree, counted as `maxNodes` is | 400, 770 |
 * | `maxDispatchDepth` | 64 | a listener that dispatches, again and again | 674, 835 |
 * | `maxDispatchesPerTask` | 10,000 | listeners that dispatch more than once each | 400 |
 * | `maxWorkPerTask` | 10,000,000 | a task that walks a large tree again and again | 400, 407 |
 * | `maxOptionsPerSelect` | 10,000 | a select with too many options | 400, 770 |
 * | `maxFormDataEntries` | 100,000 | a `FormData` that is appended to for ever | 400, 770 |
 * | `maxSelectorLength` | 4,096 | a huge selector, checked before it is read | 400, 770 |
 * | `maxSelectorsPerList` | 256 | a list of very many selectors | 400 |
 * | `maxCompoundsPerSelector` | 64 | a very long combinator chain | 400, 407 |
 * | `maxSimplePerCompound` | 32 | very many tests on one element | 400 |
 * | `maxSelectorSteps` | 10,000,000 | one query over a large tree | 400, 407 |
 * | `maxMarkupBytes` | 1 MiB | a huge `innerHTML` string | 400, 770 |
 * | `maxStyleDeclarations` | 1,024 | a `style` of very many properties | 400 |
 * | `maxMarkupFormReferences` | 1,000 | markup whose `form="id"` radios are compared pair by pair | 407 |
 * | `maxMutationObservers` | 1,000 | observed nodes on one tree, which changes below them look at | 407, 770 |
 * | `maxMutationRecords` | 100,000 | unread records, the nodes they list and all below a removed one | 400, 770 |
 * | `maxMutationRecordBytes` | 16 MiB | old values and removed text kept by those records | 400, 770 |
 * | `maxNodesWhileRecordsWait` | 200,000 | nodes made while any record is unread, which it may keep alive | 400, 770 |
 * | `maxBytesWhileRecordsWait` | 32 MiB | text and attribute bytes added in that time | 400, 770 |
 * | `maxObservedTargets` | 1,000 | nodes one observer holds on to; can be lowered, not raised | 400, 770 |
 * | `maxMutationDeliveryChain` | 1,000 | callbacks that change what they observe, for ever | 835 |
 * | `maxAnimationFrames` | 1,000 | frames requested and never run | 400, 770 |
 *
 * The tree values are BR04's (`dom-port`), whose depth is the one Blink allows.
 * A value set by script counts as attribute bytes do. `maxTextOutputBytes` also
 * bounds the text joined for a textarea or an option, and the names and values
 * one `FormData` holds.
 *
 * `maxNodes` and `maxTreeBytes` count **one tree**: the document's, or a detached
 * one. A garbage-collected library cannot know how many unreferenced nodes are
 * still alive, and a lifetime counter would fail long test files for nothing.
 * A tree is the only thing that dom-env walks, so it is the thing to bound.
 */
/** The defaults in the table above. Frozen. */
export const DEFAULT_DOM_ENV_BUDGET: DomEnvBudget = Object.freeze({
  maxDepth: 512,
  maxNodes: 100_000,
  maxAttributesPerElement: 256,
  maxNameBytes: 256,
  maxValueBytes: 1024 * 1024,
  maxTextBytes: 4 * 1024 * 1024,
  maxTextOutputBytes: 16 * 1024 * 1024,
  maxTreeBytes: 64 * 1024 * 1024,
  maxListenersPerTarget: 1024,
  maxListeners: 200_000,
  maxDispatchDepth: 64,
  maxDispatchesPerTask: 10_000,
  maxWorkPerTask: 10_000_000,
  maxOptionsPerSelect: 10_000,
  maxFormDataEntries: 100_000,
  maxSelectorLength: 4096,
  maxSelectorsPerList: 256,
  maxCompoundsPerSelector: 64,
  maxSimplePerCompound: 32,
  maxSelectorSteps: 10_000_000,
  maxMarkupBytes: 1024 * 1024,
  maxStyleDeclarations: 1024,
  maxMarkupFormReferences: 1000,
  maxMutationObservers: 1000,
  maxMutationRecords: 100_000,
  maxNodesWhileRecordsWait: 200_000,
  maxBytesWhileRecordsWait: 32 * 1024 * 1024,
  maxObservedTargets: 1000,
  maxMutationRecordBytes: 16 * 1024 * 1024,
  maxMutationDeliveryChain: 1000,
  maxAnimationFrames: 1000,
});

/** Every limit of one environment. */
export interface DomEnvBudget {
  readonly maxDepth: number;
  readonly maxNodes: number;
  readonly maxAttributesPerElement: number;
  readonly maxNameBytes: number;
  readonly maxValueBytes: number;
  readonly maxTextBytes: number;
  readonly maxTextOutputBytes: number;
  readonly maxTreeBytes: number;
  readonly maxListenersPerTarget: number;
  readonly maxListeners: number;
  readonly maxDispatchDepth: number;
  readonly maxDispatchesPerTask: number;
  readonly maxWorkPerTask: number;
  readonly maxOptionsPerSelect: number;
  readonly maxFormDataEntries: number;
  readonly maxSelectorLength: number;
  readonly maxSelectorsPerList: number;
  readonly maxCompoundsPerSelector: number;
  readonly maxSimplePerCompound: number;
  readonly maxSelectorSteps: number;
  readonly maxMarkupBytes: number;
  readonly maxStyleDeclarations: number;
  readonly maxMarkupFormReferences: number;
  readonly maxMutationObservers: number;
  readonly maxMutationRecords: number;
  readonly maxNodesWhileRecordsWait: number;
  readonly maxBytesWhileRecordsWait: number;
  readonly maxObservedTargets: number;
  readonly maxMutationRecordBytes: number;
  readonly maxMutationDeliveryChain: number;
  readonly maxAnimationFrames: number;
}

/**
 * A frozen budget: the defaults, with the caller's own values on top.
 *
 * The type says `Partial<DomEnvBudget>`, but at run time a caller can pass
 * anything, and a limit of `NaN` makes `count > limit` false for ever: the
 * limit is silently off (CWE-1284). So every value must be a positive safe
 * integer, unknown keys are refused (a misspelt limit must not be ignored),
 * only own properties count (CWE-1321), and each is read exactly once.
 */
export function createDomEnvBudget(overrides: Partial<DomEnvBudget> = {}): DomEnvBudget {
  if (typeof overrides !== "object" || overrides === null) {
    throw new TypeError("budget must be an object");
  }
  const result: Record<string, number> = Object.assign(Object.create(null), DEFAULT_DOM_ENV_BUDGET);
  for (const key of Object.keys(overrides)) {
    if (!Object.hasOwn(DEFAULT_DOM_ENV_BUDGET, key)) throw new TypeError("unknown budget limit");
    const value = (overrides as Record<string, unknown>)[key];
    if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 1) {
      throw new TypeError(`budget limit ${key} must be a positive safe integer`);
    }
    // What one observer holds is a ceiling, not a setting.
    if (key === "maxObservedTargets" && value > DEFAULT_DOM_ENV_BUDGET.maxObservedTargets) {
      throw new TypeError("budget limit maxObservedTargets can only be lowered");
    }
    result[key] = value;
  }
  return Object.freeze({ ...result }) as unknown as DomEnvBudget;
}
Object.freeze(createDomEnvBudget.prototype);
Object.freeze(createDomEnvBudget);

/**
 * # Counting work
 *
 * Some costs cannot be seen from outside: how many sibling links a
 * `childNodes[i]` followed, how many nodes a move measured. The environment's
 * creator may **inject** a meter to hear them. Tests use it to hold those
 * costs linear without timing anything, and a fuel limit could use it to
 * stop a run.
 *
 * | reported | when |
 * |---|---|
 * | sibling links followed, and children copied to a snapshot | an indexed read of `childNodes` |
 * | subtree nodes visited | measuring the depth of a moved subtree |
 * | characters split | parsing a `class` value |
 * | path length | before a dispatch |
 * | a node's listeners, then one per listener called | dispatch |
 * | selector characters parsed and matching steps, in pieces | a selector query |
 * | tree nodes visited | finding labels, a form named by id, a radio group or a select's options; resetting a form |
 *
 * `step` is called before the operation changes anything, so a meter that
 * throws stops it and leaves the tree as it was. The exception is a walk that
 * finishes a change already made (settling radios and selects, a reset): what
 * it throws there is kept, the change is completed, and then it is thrown. It is a counter, and that is
 * enforced: while it runs, every change to a tree, a text, an attribute, a
 * listener, checkedness or focus of its environment, and every dispatch,
 * throws `DomRefusedError`. Reads it makes are not reported
 * back to it.
 *
 * Each environment reports only to its own meter; there is no shared count.
 */
/** With no meter injected, a step is one call that does nothing. */
export const NO_STEP: Step = Object.freeze(() => {});

/** What the creator of an environment may inject. */
export interface DomEnvMeter {
  step(amount: number): void;
}

/** The meter as the tree calls it. */
export type Step = (amount: number) => void;

/** Read `step` once, and keep calling it on the object it came from. */
export function stepOf(meter: DomEnvMeter | undefined): Step {
  if (meter === undefined) return NO_STEP;
  const step: unknown = typeof meter === "object" && meter !== null ? meter.step : undefined;
  if (typeof step !== "function") throw new TypeError("options.meter must have a step method");
  return Object.freeze((amount: number): void => {
    Reflect.apply(step, meter, [amount]);
  });
}
Object.freeze(stepOf);

/**
 * One specimen per matcher on `Expectation.prototype`, in both polarities.
 * A new matcher without a row here becomes a failing test, so it cannot be
 * added without being shown to fail under sabotage.
 */
import { Expectation, expect, fn, it } from "../../../dist/index.js";

const spy = fn();
spy(1);
const later = fn();
later();
const boom = (): never => {
  throw new Error("boom");
};

// matcher name -> [actual that passes, args, actual that passes `.not`]
const rows: Record<string, [unknown, unknown[], unknown]> = {
  toBe: [1, [1], 2],
  toEqual: [[1], [[1]], [2]],
  toStrictEqual: [[1], [[1]], [2]],
  toBeTruthy: [1, [], 0],
  toBeFalsy: [0, [], 1],
  toBeNull: [null, [], 1],
  toBeUndefined: [undefined, [], 1],
  toBeDefined: [1, [], undefined],
  toBeInstanceOf: [new Error(), [Error], 1],
  toBeNaN: [NaN, [], 1],
  toBeGreaterThan: [2, [1], 0],
  toBeGreaterThanOrEqual: [2, [1], 0],
  toBeLessThan: [0, [1], 2],
  toBeLessThanOrEqual: [0, [1], 2],
  toBeCloseTo: [1, [1], 2],
  toContain: ["ab", ["a"], "b"],
  toHaveLength: [[1], [1], []],
  toThrow: [boom, [], () => {}],
  toThrowError: [boom, [], () => {}],
  toMatch: ["ab", ["a"], "b"],
  toMatchObject: [{ a: 1 }, [{ a: 1 }], { a: 2 }],
  toContainEqual: [[[1]], [[1]], []],
  toHaveProperty: [{ a: 1 }, ["a"], {}],
  toBeTypeOf: [1, ["number"], "x"],
  toHaveBeenCalled: [spy, [], fn()],
  toHaveBeenCalledTimes: [spy, [1], fn()],
  toHaveBeenCalledOnce: [spy, [], fn()],
  toHaveBeenCalledWith: [spy, [1], fn()],
  toHaveBeenLastCalledWith: [spy, [1], fn()],
  toHaveBeenNthCalledWith: [spy, [1, 1], fn()],
  toHaveBeenCalledBefore: [spy, [later], later],
};

const call = (target: unknown, name: string, args: unknown[]): void =>
  (target as Record<string, (...a: unknown[]) => void>)[name](...args);

for (const name of Object.getOwnPropertyNames(Expectation.prototype).filter((n) => n.startsWith("to"))) {
  const row = rows[name];
  it(`asserts: ${name}`, () => {
    if (row === undefined) throw new Error(`add a specimen row for ${name}`);
    call(expect(row[0]), name, row[1]);
  });
  it(`asserts: not.${name}`, () => {
    if (row === undefined) throw new Error(`add a specimen row for ${name}`);
    // A spy compared with "called before itself" is false, so `.not` holds.
    call(expect(row[2]).not, name, row[1]);
  });
}

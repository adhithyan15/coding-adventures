import { performance } from "node:perf_hooks";
import { DynamicArray } from "@coding-adventures/dynamic-array";
import { DoublyLinkedList, LinkedList, SinglyLinkedList } from "../src/index.js";

type Mode = "front" | "middle";
type Prepared = {
  insertFront(value: number): void;
  insertAndRemoveMiddle(value: number): void;
  snapshot(): number[];
};
type Candidate = { name: string; prepare(initial: readonly number[]): Prepared };

const candidates: readonly Candidate[] = [
  {
    name: "singly-linked",
    prepare: (initial) => prepareList(new SinglyLinkedList<number>(), initial),
  },
  {
    name: "doubly-linked",
    prepare: (initial) => prepareList(new DoublyLinkedList<number>(), initial),
  },
  {
    name: "dynamic-array",
    prepare: (initial) => {
      const values = new DynamicArray<number>();
      for (const value of initial) values.append(value);
      return {
        insertFront: (value) => values.insert(0, value),
        insertAndRemoveMiddle: (value) => {
          const index = Math.floor(values.length / 2);
          values.insert(index, value);
          values.remove(index);
        },
        snapshot: () => values.toArray(),
      };
    },
  },
  {
    name: "native-array",
    prepare: (initial) => {
      const values = [...initial];
      return {
        insertFront: (value) => {
          values.unshift(value);
        },
        insertAndRemoveMiddle: (value) => {
          const index = Math.floor(values.length / 2);
          values.splice(index, 0, value);
          values.splice(index, 1);
        },
        snapshot: () => [...values],
      };
    },
  },
];

function prepareList(list: LinkedList<number>, initial: readonly number[]): Prepared {
  for (const value of initial) list.append(value);
  return {
    insertFront: (value) => list.prepend(value),
    insertAndRemoveMiddle: (value) => {
      const index = Math.floor(list.length / 2);
      list.insert(index, value);
      list.remove(index);
    },
    snapshot: () => [...list],
  };
}

function oracle(initial: readonly number[], values: readonly number[], mode: Mode): number[] {
  const expected = [...initial];
  for (const value of values) {
    if (mode === "front") expected.unshift(value);
    else {
      const index = Math.floor(expected.length / 2);
      expected.splice(index, 0, value);
      expected.splice(index, 1);
    }
  }
  return expected;
}

function apply(prepared: Prepared, values: readonly number[], mode: Mode): void {
  for (const value of values) {
    if (mode === "front") prepared.insertFront(value);
    else prepared.insertAndRemoveMiddle(value);
  }
}

function equal(left: readonly number[], right: readonly number[]): boolean {
  return left.length === right.length && left.every((value, index) => value === right[index]);
}

function assertMatches(label: string, actual: readonly number[], expected: readonly number[]): void {
  if (!equal(actual, expected)) throw new Error(`${label}: benchmark correctness check failed`);
}

function correctnessPreflight(): void {
  const initial = Array.from({ length: 7 }, (_, index) => index);
  const operations = Array.from({ length: 11 }, (_, index) => 100 + index);
  for (const mode of ["front", "middle"] as const) {
    const expected = oracle(initial, operations, mode);
    for (const candidate of candidates) {
      const prepared = candidate.prepare(initial);
      apply(prepared, operations, mode);
      assertMatches(`${candidate.name}/${mode} preflight`, prepared.snapshot(), expected);
    }
  }
}

function runTimedScenario(mode: Mode, initialSize: number, operationCount: number): Array<{
  candidate: string;
  elapsedMs: number;
}> {
  const initial = Array.from({ length: initialSize }, (_, index) => index);
  const operations = Array.from({ length: operationCount }, (_, index) => initialSize + index);
  const expected = oracle(initial, operations, mode);
  const results = [];
  for (const candidate of candidates) {
    const prepared = candidate.prepare(initial);
    const started = performance.now();
    apply(prepared, operations, mode);
    const elapsedMs = performance.now() - started;
    assertMatches(`${candidate.name}/${mode} timed run`, prepared.snapshot(), expected);
    results.push({ candidate: candidate.name, elapsedMs: Number(elapsedMs.toFixed(3)) });
  }
  return results;
}

correctnessPreflight();
const workload = { initialSize: 256, operationCount: 512 };
const results = [
  { mode: "front", ...workload, timings: runTimedScenario("front", workload.initialSize, workload.operationCount) },
  { mode: "middle insert/remove", ...workload, timings: runTimedScenario("middle", workload.initialSize, workload.operationCount) },
];
console.log(JSON.stringify({ note: "descriptive single-run timings; not a performance claim", results }, null, 2));

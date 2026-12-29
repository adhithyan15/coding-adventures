import { performance } from "node:perf_hooks";
import { RingBufferDeque } from "../src/index.js";

interface Candidate {
  name: string;
  run(initial: readonly number[], operations: readonly number[], mode: "front" | "back"): number[];
}

const candidates: Candidate[] = [
  {
    name: "ring-buffer-deque",
    run(initial, operations, mode) {
      const deque = new RingBufferDeque<number>();
      for (const value of initial) deque.pushBack(value);
      for (const value of operations) mode === "front" ? deque.pushFront(value) : deque.pushBack(value);
      return deque.toArray();
    },
  },
  {
    name: "native-array",
    run(initial, operations, mode) {
      const values = [...initial];
      for (const value of operations) mode === "front" ? values.unshift(value) : values.push(value);
      return values;
    },
  },
];

function expectedFor(initial: readonly number[], operations: readonly number[], mode: "front" | "back"): number[] {
  const expected = [...initial];
  for (const value of operations) mode === "front" ? expected.unshift(value) : expected.push(value);
  return expected;
}

function assertEqual(label: string, actual: readonly number[], expected: readonly number[]): void {
  if (actual.length !== expected.length || actual.some((value, index) => value !== expected[index])) {
    throw new Error(`${label} correctness check failed`);
  }
}

function run(mode: "front" | "back", size: number, count: number): Array<{ candidate: string; milliseconds: number }> {
  const initial = Array.from({ length: size }, (_, index) => index);
  const operations = Array.from({ length: count }, (_, index) => size + index);
  const expected = expectedFor(initial, operations, mode);
  const results = [];
  for (const candidate of candidates) {
    assertEqual(`${candidate.name}/${mode} preflight`, candidate.run(initial.slice(0, 8), operations.slice(0, 16), mode), expectedFor(initial.slice(0, 8), operations.slice(0, 16), mode));
    const started = performance.now();
    const actual = candidate.run(initial, operations, mode);
    const milliseconds = performance.now() - started;
    assertEqual(`${candidate.name}/${mode} timed`, actual, expected);
    results.push({ candidate: candidate.name, milliseconds: Number(milliseconds.toFixed(3)) });
  }
  return results;
}

console.log(JSON.stringify({
  note: "single-run descriptive timing; no portable performance claim",
  workloads: [
    { mode: "front", initialSize: 512, operationCount: 1024, timings: run("front", 512, 1024) },
    { mode: "back", initialSize: 512, operationCount: 1024, timings: run("back", 512, 1024) },
  ],
}, null, 2));

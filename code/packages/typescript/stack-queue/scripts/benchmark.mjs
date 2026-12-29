import { performance } from "node:perf_hooks";
import { Queue, Stack } from "../dist/index.js";

function check(condition, message) {
  if (!condition) throw new Error(`benchmark correctness check failed: ${message}`);
}

const rounds = Number(process.env.BENCH_ROUNDS ?? 500_000);
if (!Number.isSafeInteger(rounds) || rounds < 1) throw new RangeError("BENCH_ROUNDS must be a positive safe integer");

function preflight() {
  const stack = new Stack();
  const queue = new Queue();
  for (const value of [undefined, 2, 3]) {
    stack.push(value);
    queue.enqueue(value);
  }
  for (const value of [3, 2, undefined]) check(stack.pop() === value, `stack preflight ${String(value)}`);
  for (const value of [undefined, 2, 3]) check(queue.dequeue() === value, `queue preflight ${String(value)}`);
}

preflight();

const stack = new Stack();
const stackStart = performance.now();
for (let i = 0; i < rounds; i += 1) stack.push(i);
const stackValues = [];
for (let i = 0; i < rounds; i += 1) stackValues.push(stack.pop());
const stackMs = performance.now() - stackStart;
for (let i = 0; i < rounds; i += 1) check(stackValues[i] === rounds - i - 1, `stack value ${i}`);

const queue = new Queue();
const queueStart = performance.now();
for (let i = 0; i < rounds; i += 1) queue.enqueue(i);
const queueValues = [];
for (let i = 0; i < rounds; i += 1) queueValues.push(queue.dequeue());
const queueMs = performance.now() - queueStart;
for (let i = 0; i < rounds; i += 1) check(queueValues[i] === i, `queue value ${i}`);

console.log("Correctness preflight and post-timing order checks passed.");
console.log(`operations per container: ${rounds * 2}`);
console.log(`built-in stack push/pop: ${stackMs.toFixed(2)} ms (${((rounds * 2) / (stackMs / 1000)).toFixed(0)} ops/s)`);
console.log(`built-in queue enqueue/dequeue: ${queueMs.toFixed(2)} ms (${((rounds * 2) / (queueMs / 1000)).toFixed(0)} ops/s)`);
console.log("Single-run descriptive timings; no cache or garbage-collection attribution.");

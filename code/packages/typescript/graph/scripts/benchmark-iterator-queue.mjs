/**
 * Bounded queue microbenchmark for the BFS iterator's dequeue choice.
 * This measures array queue mechanics alone, not whole-graph traversal or
 * cache misses. Run with Node 24; timing depends on JIT, GC and machine load.
 */
import { cpus } from "node:os";
import { performance } from "node:perf_hooks";

function consumeWithShift(size) {
  const queue = Array.from({ length: size }, (_, index) => index);
  let checksum = 0;
  while (queue.length > 0) checksum += queue.shift();
  return checksum;
}

function consumeWithIndex(size) {
  const queue = Array.from({ length: size }, (_, index) => index);
  let checksum = 0;
  for (let index = 0; index < queue.length; index++) checksum += queue[index];
  return checksum;
}

function median(samples) {
  const sorted = samples.toSorted((left, right) => left - right);
  return sorted[Math.floor(sorted.length / 2)];
}

function measure(run, size) {
  for (let warmup = 0; warmup < 3; warmup++) run(size);
  const samples = [];
  for (let trial = 0; trial < 7; trial++) {
    const start = performance.now();
    const checksum = run(size);
    samples.push(performance.now() - start);
    if (checksum !== (size * (size - 1)) / 2) {
      throw new Error("Queue checksum mismatch");
    }
  }
  return median(samples);
}

console.log(`Node ${process.version}, ${process.platform}/${process.arch}, ${cpus()[0]?.model ?? "unknown CPU"}`);
console.log("size, shift median ms, indexed median ms (7 trials, 3 warmups)");
for (const size of [2_048, 8_192, 32_768]) {
  console.log(`${size}, ${measure(consumeWithShift, size).toFixed(3)}, ${measure(consumeWithIndex, size).toFixed(3)}`);
}

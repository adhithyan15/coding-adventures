import { OpenAddressingHashTable } from "../src/open-addressing-hash-table.js";
import { SeparateChainingHashTable } from "../src/separate-chaining-hash-table.js";

interface Candidate {
  readonly name: string;
  create(): {
    set(key: number, value: number): unknown;
    get(key: number): number | undefined;
    delete(key: number): boolean;
    entries(): Iterable<[number, number]>;
  };
}

const candidates: readonly Candidate[] = [
  {
    name: "open-addressing",
    create: () => new OpenAddressingHashTable<number, number>((key) => key, (a, b) => a === b),
  },
  {
    name: "separate-chaining",
    create: () => new SeparateChainingHashTable<number, number>((key) => key, (a, b) => a === b),
  },
  {
    name: "native-Map",
    create: () => new Map<number, number>(),
  },
];

function initialEntries(count: number): Array<[number, number]> {
  return Array.from({ length: count }, (_, key): [number, number] => [key, key * 3]);
}

function expectedEntries(initial: readonly [number, number][], insertionCount: number): Array<[number, number]> {
  const expected = new Map<number, number>(initial);
  for (let key = initial.length; key < initial.length + insertionCount; key += 1) {
    expected.set(key, key * 3);
  }
  for (let key = initial.length; key < initial.length + insertionCount; key += 3) {
    expected.delete(key);
  }
  return [...expected.entries()];
}

function apply(candidate: Candidate, initial: readonly [number, number][], insertionCount: number): Array<[number, number]> {
  const table = candidate.create();
  for (const [key, value] of initial) table.set(key, value);
  for (let key = initial.length; key < initial.length + insertionCount; key += 1) {
    table.set(key, key * 3);
  }
  for (let key = 0; key < initial.length + insertionCount; key += 1) {
    if (table.get(key) !== key * 3) throw new Error(`${candidate.name}: lookup mismatch at ${key}`);
  }
  for (let key = initial.length; key < initial.length + insertionCount; key += 3) {
    if (!table.delete(key)) throw new Error(`${candidate.name}: expected delete of ${key}`);
  }
  return [...table.entries()];
}

function assertEqual(label: string, actual: readonly [number, number][], expected: readonly [number, number][]): void {
  if (actual.length !== expected.length || actual.some(([key, value], index) => {
    const pair = expected[index];
    return pair === undefined || pair[0] !== key || pair[1] !== value;
  })) {
    throw new Error(`${label}: benchmark correctness check failed`);
  }
}

function run(initialSize: number, insertionCount: number): Array<{ candidate: string; milliseconds: number }> {
  const initial = initialEntries(initialSize);
  const expected = expectedEntries(initial, insertionCount);
  const results = [];
  for (const candidate of candidates) {
    assertEqual(
      `${candidate.name}/preflight`,
      apply(candidate, initial.slice(0, 8), 16),
      expectedEntries(initial.slice(0, 8), 16),
    );
    const started = performance.now();
    const actual = apply(candidate, initial, insertionCount);
    const milliseconds = performance.now() - started;
    assertEqual(`${candidate.name}/timed`, actual, expected);
    results.push({ candidate: candidate.name, milliseconds: Number(milliseconds.toFixed(3)) });
  }
  return results;
}

console.log(JSON.stringify({
  note: "single-run descriptive timings after Map correctness preflight; no portable performance claim",
  initialSize: 256,
  insertedCount: 1024,
  workloads: run(256, 1024),
}, null, 2));

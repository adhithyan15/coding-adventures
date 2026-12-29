# TypeScript Stack and Queue Adapters

## Purpose

Provide standalone generic LIFO and FIFO containers that accept storage adapters while remaining usable without sibling packages. The package has no runtime dependencies.

## Public API

Export `Stack<T>`, `Queue<T>`, `StackStorage<T>`, and `QueueStorage<T>`.

Both classes accept an optional adapter in their constructor. A stack adapter supplies `length`, `push(value)`, `pop()`, `peek()`, `clear()`, and `snapshot()`; a queue adapter supplies `length`, `enqueue(value)`, `dequeue()`, `peek()`, `clear()`, and `snapshot()`. Length is a non-negative safe integer. Pop/dequeue/peek on empty storage return `undefined`; snapshots are independent arrays in logical iteration order. Adapters must preserve their respective LIFO/FIFO ordering and clear all stored elements on `clear`.

`Stack<T>` exposes `push(value): void`, `pop(): T`, `peek(): T`, `len(): number`, `isEmpty(): boolean`, `clear(): void`, and `[Symbol.iterator](): IterableIterator<T>`. Stack iteration snapshots top to bottom. `Queue<T>` exposes `enqueue(value): void`, `dequeue(): T`, `peek(): T`, `len(): number`, `isEmpty(): boolean`, `clear(): void`, and `[Symbol.iterator](): IterableIterator<T>`. Queue iteration snapshots front to back.

Empty pop/dequeue/peek throws `RangeError`. Stored `undefined` is valid: emptiness is determined by length, not the returned value. Iterators are snapshots and do not observe later mutations. The facade never exposes its adapter. Callers must not mutate an injected adapter through another alias while it is in use; external alias mutation violates facade invariants. Mutations must change adapter length by exactly one, and clear must leave length zero. Push/enqueue throws `RangeError` without calling the adapter when its current length is `Number.MAX_SAFE_INTEGER`. Invalid lengths, incorrect mutation deltas, and snapshot lengths inconsistent with adapter length fail with `TypeError`.

Built-in stack operations are amortized O(1) except snapshot/iteration O(n). The built-in queue is a growable circular buffer with checked growth, amortized O(1) enqueue/dequeue and O(1) peek/length; clear is O(n), snapshots O(n). Complexity for injected adapters depends on their implementation. These classes make no thread-safety or reentrancy guarantee.

## Validation

Compare built-in and test adapters against independent JavaScript array models across exhaustive short operation histories and seeded byte-operation replay. Cover empty errors, stored `undefined`, clear and reuse, snapshots/aliasing, adapter contract failures, and iteration order. Build and run coverage, then pack and install this package in an isolated strict NodeNext ESM consumer. Separately install offline sibling package tarballs and verify stack adapters backed by DynamicArray and DoublyLinkedList, and queue adapters backed by DoublyLinkedList and RingDeque.

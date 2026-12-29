# @coding-adventures/stack-queue

Standalone generic stack and queue facades with optional storage adapters. Without an adapter, `Stack<T>` uses an array and `Queue<T>` uses a growable circular buffer.

```ts
import { Queue, Stack } from "@coding-adventures/stack-queue";

const stack = new Stack<number>();
stack.push(10);
stack.push(20);
stack.pop(); // 20

const queue = new Queue<string>();
queue.enqueue("first");
queue.dequeue(); // "first"
```

The exported `StackStorage<T>` and `QueueStorage<T>` interfaces document the minimum adapter methods. Stack iterators snapshot top-to-bottom; queue iterators snapshot front-to-back. Empty `pop`, `dequeue`, and `peek` operations throw `RangeError`; `undefined` remains a valid stored value. Adapter lengths must be non-negative safe integers, and each mutation must change length by exactly one (or reset it to zero for clear). Push/enqueue throws `RangeError` at `Number.MAX_SAFE_INTEGER` before calling the adapter. Injected adapters must preserve ordering and should not be mutated through external aliases while the facade is in use.

There are no runtime dependencies. Built-in push/pop/enqueue/dequeue are amortized O(1), peek and length O(1), and snapshots O(n). Adapter performance depends on the supplied implementation. Thread-safety and reentrancy are not guaranteed.

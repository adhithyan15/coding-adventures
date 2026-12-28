# @coding-adventures/ring-buffer-deque

`RingBufferDeque<T>` is a generic deque implemented with private circular-array
storage. It provides `pushFront`, `pushBack`, `popFront`, `popBack`,
`peekFront`, `peekBack`, `len`, `isEmpty`, `clear`, and iteration.

```ts
import { RingBufferDeque } from "@coding-adventures/ring-buffer-deque";

const queue = new RingBufferDeque<number>({ initialCapacity: 8 });
queue.pushBack(10);
queue.pushFront(5);
console.log(queue.popFront()); // 5
```

Empty pops and peeks throw `RangeError`. Capacity options are nonnegative safe
integers up to the JavaScript array limit; growth is checked against
`maxCapacity` before state changes. Default capacity is zero. `undefined` is a
valid `T` because occupancy is tracked separately from slot values. `clear`
releases occupied references and retains capacity. Iterators are shallow
snapshots taken at iterator creation.

Endpoint push/pop and peeks are amortized O(1), with O(n) work when storage
must grow. Snapshot iteration takes O(n) time and temporary space.

## Optional benchmark

`npm run benchmark` first compares every candidate's front/back operation
results against a native-array oracle. It then times fixed workloads and checks
final state again. Results are one local descriptive sample; there are no
thresholds or portable performance claims. The benchmark is not part of BUILD
or runtime package dependencies.

# @coding-adventures/linked-list

Two mutable linked-list implementations with the same checked API:
`SinglyLinkedList<T>` and `DoublyLinkedList<T>`. Both keep their node endpoints
private and implement `LinkedList<T>`.

```ts
import { DoublyLinkedList } from "@coding-adventures/linked-list";

const values = new DoublyLinkedList<number>();
values.prepend(2);
values.insert(1, 3);
values.append(4);
console.log([...values]);
```

`length` and `len()` report element count. `get`, `set`, and `remove` accept
integer indexes in `[0, length)`. `insert` accepts `[0, length]` and inserts
before that position. Invalid indexes and `popFront`/`popBack` on an empty list
throw `RangeError`. `clear` drops the list's endpoints. Iterators take a shallow snapshot of element values when
`[Symbol.iterator]()` is called, so later structural/list-value mutations do
not affect an iterator already acquired. Object values are not deep-cloned.

## Operation costs

| Operation | Singly linked | Doubly linked |
|---|---:|---:|
| `prepend`, `append`, `popFront` | O(1) | O(1) |
| `popBack` | O(n) | O(1) |
| `get`, `set` at valid index `i` | O(i + 1) | O(min(i, n - 1 - i) + 1) |
| interior `insert` at index `i` | O(i + 1) | O(min(i, n - 1 - i) + 1) |
| `remove` at index `i` | O(1) at head, otherwise O(i + 1) | O(min(i, n - 1 - i) + 1) |
| endpoint `insert` | O(1) | O(1) |
| `clear` | O(1) | O(1) |
| snapshot iteration | O(n) time and space | O(n) time and space |

Indexed insertion/removal rewires a constant number of links after locating
the target node. Endpoint cases use direct head/tail links. Values, including
`undefined`, are stored without special equality or sentinel behavior.


## Optional benchmark

Run `npm run benchmark` after the package `BUILD` has built its sibling
DynamicArray dev dependency. The command checks both implementations against a
native-array oracle before timing, then verifies final state after each timed
workload. It compares 512 front insertions and 512 middle insert/remove pairs
starting from 256 values across singly linked, doubly linked, DynamicArray, and
native arrays. Timings are one local descriptive sample with no thresholds or
portable performance claim. The benchmark is not part of `BUILD` or package
runtime dependencies.

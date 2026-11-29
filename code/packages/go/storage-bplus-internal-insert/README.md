# B+ tree internal separator insertion and split planning

`Insert` decodes a canonical internal page, inserts one separator in bytewise
key order, and encodes at the source width. It preserves the original leftmost
route, keeps inputs caller-owned, and returns detached page bytes.

`PlanInsert` shares that ordered insertion. If it fits, it returns the inserted
page in `Plan.Left` with `Right` and `Separator` nil. Only the slotted-page
capacity error enters split planning. A candidate promotes one separator,
leaving its key out of both children and using its associated right child as
the right page's leftmost child. Both child pages retain the source width.
Unary pages are valid. The planner picks the feasible promotion minimizing the
absolute difference between the two pages' encoded demands; equal costs choose
the smallest separator ordinal. The promoted key must also fit as the only
separator on a page of that width. A split is represented by non-nil `Right`,
including when the promoted key itself is empty.

Run `sh BUILD` on Unix or execute each direct Go command in `BUILD_windows`.
The bounded partition campaign is:

```sh
go test -run=^$ -fuzz=FuzzPlanInsertAgainstPartitionModel -fuzztime=100000x -parallel=1 .
```
